use crate::{
    error::Result,
    importer::paystub::PAYSTUB_SOURCE_PREFIX,
    journal_rewriter::find_voided,
    models::transaction::Transaction,
    parser::journal::parse_journal_str,
    store::collect_journal_files,
};
use std::path::Path;
use chrono::NaiveDate;
use rust_decimal::Decimal;
use rusqlite::Connection;
use std::collections::HashSet;
use std::str::FromStr;
use uuid::Uuid;

#[derive(Debug, Clone)]
pub struct DuplicateInfo {
    pub candidate_index: usize,
    pub existing_id:     Uuid,
    pub existing_date:   NaiveDate,
    pub existing_payee:  String,
    /// The matching entry is one the household voided (commented out with a
    /// `glean-void` marker) — it is not in the cache, so it was found by
    /// reading the journals. Re-importing its statement must not resurrect it.
    pub voided:          bool,
    /// The `glean-import-source` of the row that was matched, when it differs
    /// from the incoming file's own source (the preview names it so a skipped
    /// row's origin is visible). `None` for a same-source or hand-entered row.
    pub existing_source: Option<String>,
}

/// The one rule behind `[import.dedup] own_statement_only`: for a listed
/// account an existing row may match only when it came from this import's own
/// source, or was entered by hand (no source, or `manual`).
fn source_may_match(own_only: bool, incoming: Option<&str>, existing: &str) -> bool {
    !own_only || existing.is_empty() || existing == "manual" || incoming == Some(existing)
}

/// `Some(existing)` when the matched row's source is worth naming.
fn differing_source(incoming: Option<&str>, existing: &str) -> Option<String> {
    (!existing.is_empty() && existing != "manual" && incoming != Some(existing)).then(|| existing.to_string())
}

/// For each candidate transaction, check whether a matching transaction already
/// exists in the DB (same account, ±1 day, same SIGNED amount in Rust).
///
/// Occurrence-aware (hledger model): the dedup key is `(the institution account
/// for this import, ~date, signed amount)`. Signed — not absolute — so a charge
/// and its equal-size refund/reversal on the same account are never collapsed.
/// For each key we skip
/// only as many candidates as there are
/// existing ledger rows — so `max(0, incoming - existing)` genuine repeats import
/// (two identical $5.50 transit fares the same day both survive), while a true
/// re-import of already-present charges is fully skipped. This is enforced by
/// *consuming* each existing row once: an existing transaction claimed as the
/// "original" of one duplicate cannot also match a second identical candidate.
///
/// `institution_account` is the account this statement's rows are booked to —
/// `importer::builder::institution_account` / `custom_parser_account`, i.e. the
/// `[import.accounts]` override or the parser's default.
///
/// A paystub's net leg is matched over a wider window, `paystub_window_days`
/// (`[paystub] match_window_days`): it stands for a bank deposit that may
/// land days from the pay date. That is the window a stub imported *after*
/// the statement searches for the deposit to void, so the two orders agree —
/// a stub imported *before* the statement makes the later deposit a
/// duplicate of its net leg instead of new money counted twice.
pub fn find_duplicates(
    conn: &Connection,
    candidates: &[Transaction],
    institution_account: &str,
    paystub_window_days: u32,
    own_statement_only: bool,
) -> Result<Vec<DuplicateInfo>> {
    find_duplicates_seeded(conn, candidates, institution_account, paystub_window_days, own_statement_only, HashSet::new())
}

/// [`find_duplicates`] with some ledger rows already claimed.
///
/// A batch import re-checks a file's *new* rows just before committing it,
/// against a ledger that now holds the batch's earlier files. Those new rows
/// are what is left after the preview paired the file's other rows with
/// ledger rows; a re-check that forgot those pairings would hand the same
/// ledger rows out a second time and drop a genuine repeat (one fare in the
/// ledger, two on the statement: the second is real). `consumed` carries the
/// preview's pairings in, so only rows the batch itself added can match.
pub fn find_duplicates_seeded(
    conn: &Connection,
    candidates: &[Transaction],
    institution_account: &str,
    paystub_window_days: u32,
    own_statement_only: bool,
    mut consumed: HashSet<Uuid>,
) -> Result<Vec<DuplicateInfo>> {
    let mut duplicates = Vec::new();
    // Existing ledger rows already claimed as the original of a duplicate.
    // One account is in play for the whole call — `institution_account` — so the
    // id alone identifies a claimed row.

    for (idx, candidate) in candidates.iter().enumerate() {
        // Match ONLY on the leg this import books to. The same real transaction
        // always lands on the same institution account, but the other leg is a
        // category — and categories are SHARED across institutions, so matching
        // on one causes false cross-account duplicates once rules have run (two
        // cards both tagged expenses:food:groceries), not just the
        // `:uncategorized` offset.
        //
        // Report `B:B-03`: this used to be a prefix test for
        // `assets:`/`liabilities:`, which had it both ways. A rule pointing a
        // payee at a card account (`liabilities:credit:amex`) put the
        // *categorized* leg back in scope — categorization runs before dedup —
        // so a genuinely new statement row was skipped as a duplicate of an
        // unrelated charge on that card. And an `[import.accounts]` value
        // outside those two trees matched no leg at all, silently disabling
        // dedup for that institution (`validate_import_accounts` now rejects
        // that mapping at load, per standing decision C2; naming the account
        // here closes the other half).
        let Some(posting) = candidate.postings.iter().find(|p| p.account == institution_account)
        else {
            continue;
        };
        if let Some(info) = find_matching_transaction(
            conn, &candidate.date, &posting.account, posting.amount, paystub_window_days,
            own_statement_only.then_some(candidate.import_source.as_deref()), &consumed,
        )? {
            consumed.insert(info.0);
            duplicates.push(DuplicateInfo {
                candidate_index: idx,
                existing_id:     info.0,
                existing_date:   info.1,
                existing_payee:  info.2,
                voided:          false,
                existing_source: differing_source(candidate.import_source.as_deref(), &info.3),
            });
        }
    }

    Ok(duplicates)
}

fn find_matching_transaction(
    conn: &Connection,
    date: &NaiveDate,
    account: &str,
    amount: Decimal,
    paystub_window_days: u32,
    // `Some(incoming source)` when `own_statement_only` applies to this account.
    own_only: Option<Option<&str>>,
    consumed: &HashSet<Uuid>,
) -> Result<Option<(Uuid, NaiveDate, String, String)>> {
    let date_str = date.format("%Y-%m-%d").to_string();
    // ±1 day for a statement row; a paystub's net leg up to its own window.
    let reach = paystub_window_days.max(1);
    // Fetch transactions with a posting on this exact account within ±1 day.
    // Never CAST amounts — fetch as TEXT and compare in Rust.
    //
    // Order by distance from the candidate date so an EXACT-date row is consumed
    // before any ±1-day neighbour. Without this, identical-amount charges on
    // consecutive days (e.g. a $3100 transfer on 09-30/10-01/10-02) let each
    // candidate steal a neighbour's exact match, stranding one as a spurious "new"
    // charge → double-count. (t.date, t.id break ties deterministically.)
    let sql = "
        SELECT t.id, t.date, t.payee, p.amount, COALESCE(t.import_source, '')
        FROM transactions t
        JOIN postings p ON p.transaction_id = t.id
        WHERE p.account = ?1
          AND t.date BETWEEN date(?2, ?3) AND date(?2, ?4)
        ORDER BY ABS(julianday(t.date) - julianday(?2)), t.date, t.id
    ";

    let mut stmt = conn.prepare(sql)?;
    let rows = stmt.query_map(
        rusqlite::params![account, date_str, format!("-{reach} day"), format!("+{reach} day")],
        |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, String>(4)?,
            ))
        },
    )?;

    for row in rows {
        let (id_str, row_date_str, payee, amt_str, source) = row?;
        let Ok(row_date) = NaiveDate::parse_from_str(&row_date_str, "%Y-%m-%d") else { continue };
        if let Some(incoming) = own_only {
            if !source_may_match(true, incoming, &source) { continue; }
        }
        let window = if source.starts_with(PAYSTUB_SOURCE_PREFIX) { reach } else { 1 };
        if (row_date - *date).num_days().unsigned_abs() > u64::from(window) {
            continue;
        }
        if let Ok(existing_amount) = Decimal::from_str(&amt_str) {
            // Match the SIGNED amount, not the absolute value: a charge (e.g.
            // liabilities:credit:amex -$50) and its refund (+$50) share account,
            // magnitude, and date but move money in OPPOSITE directions — they are
            // distinct events, never the same transaction re-imported. A true
            // duplicate always carries the same sign on the same account.
            if existing_amount == amount {
                let existing_id = id_str.parse::<Uuid>().unwrap_or_else(|_| Uuid::nil());
                // Skip existing rows already claimed by an earlier identical candidate
                // in this same batch — that is what makes a surplus repeat import.
                if consumed.contains(&existing_id) {
                    continue;
                }
                return Ok(Some((existing_id, row_date, payee, source)));
            }
        }
    }

    Ok(None)
}

/// Candidates (not already in `already`) that match an entry the household
/// *voided*. A voided block is commented out, so the cache — and therefore
/// [`find_duplicates`] — never sees it; without this, re-importing the
/// statement brings a voided transaction back as new.
///
/// Same rule as the live check: the statement's own leg, ±1 day, same signed
/// amount, each voided entry consumed once. A voided entry that carries the
/// same source file name, line and amount as the candidate matches first,
/// whatever its date, because that is the very row that was voided.
pub fn find_voided_duplicates(
    journal_dir: &Path,
    candidates: &[Transaction],
    institution_account: &str,
    own_statement_only: bool,
    already: &HashSet<usize>,
) -> Vec<DuplicateInfo> {
    let mut voided: Vec<Transaction> = Vec::new();
    for path in collect_journal_files(journal_dir) {
        let Ok(text) = std::fs::read_to_string(&path) else { continue };
        let blocks = find_voided(&text);
        if blocks.is_empty() { continue; }
        let src = path.to_string_lossy().to_string();
        for b in blocks {
            // An unparseable block simply cannot match; it must not fail the import.
            if let Ok(txs) = parse_journal_str(&b.text, &src, &src) {
                voided.extend(txs);
            }
        }
    }
    if voided.is_empty() { return Vec::new(); }

    let base = |p: &str| Path::new(p).file_name().map(|n| n.to_os_string());
    let mut used = vec![false; voided.len()];
    let mut out: Vec<DuplicateInfo> = Vec::new();
    let mut matched: HashSet<usize> = HashSet::new();
    let info = |idx: usize, v: &Transaction| DuplicateInfo {
        candidate_index: idx,
        existing_id:     v.id,
        existing_date:   v.date,
        existing_payee:  v.payee.clone(),
        voided:          true,
        existing_source: differing_source(
            candidates[idx].import_source.as_deref(), v.import_source.as_deref().unwrap_or(""),
        ),
    };
    // `[import.dedup] own_statement_only`: a voided row from another source
    // never matches, exactly as in the live check.
    let may = |c: &Transaction, v: &Transaction| source_may_match(
        own_statement_only, c.import_source.as_deref(), v.import_source.as_deref().unwrap_or(""),
    );

    // Pass 1: the exact source row. File name and line alone are not enough —
    // banks often name every download the same, so a later statement's line 2
    // is a different charge — so the row must also be the same money.
    for (idx, c) in candidates.iter().enumerate() {
        if already.contains(&idx) { continue; }
        let (Some(cf), Some(cl)) = (c.import_file.as_deref(), c.import_line) else { continue };
        let Some(posting) = c.postings.iter().find(|p| p.account == institution_account) else { continue };
        let hit = voided.iter().enumerate().find(|(i, v)| {
            !used[*i]
                && may(c, v)
                && v.import_line == Some(cl)
                && v.import_file.as_deref().is_some_and(|vf| vf == cf || (base(vf).is_some() && base(vf) == base(cf)))
                && v.postings.iter().any(|vp| vp.account == institution_account && vp.amount == posting.amount)
        });
        if let Some((i, v)) = hit {
            used[i] = true;
            matched.insert(idx);
            out.push(info(idx, v));
        }
    }

    // Pass 2: the usual date / account / signed-amount match.
    for (idx, c) in candidates.iter().enumerate() {
        if already.contains(&idx) || matched.contains(&idx) { continue; }
        let Some(posting) = c.postings.iter().find(|p| p.account == institution_account) else { continue };
        let hit = voided.iter().enumerate()
            .filter(|(i, v)| {
                !used[*i]
                    && may(c, v)
                    && (v.date - c.date).num_days().abs() <= 1
                    && v.postings.iter().any(|vp| vp.account == institution_account && vp.amount == posting.amount)
            })
            .min_by_key(|(_, v)| (v.date - c.date).num_days().abs());
        if let Some((i, v)) = hit {
            used[i] = true;
            out.push(info(idx, v));
        }
    }
    out
}
