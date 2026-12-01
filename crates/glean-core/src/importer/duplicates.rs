use crate::{
    error::Result,
    importer::paystub::PAYSTUB_SOURCE_PREFIX,
    index::LedgerIndex,
    journal_rewriter::find_voided,
    models::transaction::Transaction,
    parser::journal::parse_journal_str,
    store::collect_journal_files,
};
use chrono::NaiveDate;
use rust_decimal::Decimal;
use std::collections::HashSet;
use std::path::Path;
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
    index: &LedgerIndex,
    candidates: &[Transaction],
    institution_account: &str,
    paystub_window_days: u32,
    own_statement_only: bool,
) -> Result<Vec<DuplicateInfo>> {
    find_duplicates_seeded(
        index,
        candidates,
        institution_account,
        paystub_window_days,
        own_statement_only,
        HashSet::new(),
    )
}

pub fn find_duplicates_seeded(
    index: &LedgerIndex,
    candidates: &[Transaction],
    institution_account: &str,
    paystub_window_days: u32,
    own_statement_only: bool,
    mut consumed: HashSet<Uuid>,
) -> Result<Vec<DuplicateInfo>> {
    let mut duplicates = Vec::new();

    for (idx, candidate) in candidates.iter().enumerate() {
        let Some(posting) = candidate
            .postings
            .iter()
            .find(|p| p.account == institution_account)
        else {
            continue;
        };
        if let Some(info) = find_matching_transaction(
            index,
            &candidate.date,
            &posting.account,
            posting.amount,
            paystub_window_days,
            own_statement_only.then_some(candidate.import_source.as_deref()),
            &consumed,
        ) {
            consumed.insert(info.0);
            duplicates.push(DuplicateInfo {
                candidate_index: idx,
                existing_id: info.0,
                existing_date: info.1,
                existing_payee: info.2,
                voided: false,
                existing_source: differing_source(candidate.import_source.as_deref(), &info.3),
            });
        }
    }

    Ok(duplicates)
}

fn find_matching_transaction(
    index: &LedgerIndex,
    date: &NaiveDate,
    account: &str,
    amount: Decimal,
    paystub_window_days: u32,
    own_only: Option<Option<&str>>,
    consumed: &HashSet<Uuid>,
) -> Option<(Uuid, NaiveDate, String, String)> {
    let reach = paystub_window_days.max(1);
    let &acct_id = index.account_ids.get(account)?;

    let mut matches: Vec<(u64, NaiveDate, String, Uuid, String, String)> = Vec::new();
    for (tx_idx, tx) in index.transactions.iter().enumerate() {
        let dist = (tx.date - *date).num_days().unsigned_abs();
        if dist > u64::from(reach) {
            continue;
        }
        let source = tx.import_source.as_deref().unwrap_or("");
        if let Some(incoming) = own_only {
            if !source_may_match(true, incoming, source) {
                continue;
            }
        }
        let window = if source.starts_with(PAYSTUB_SOURCE_PREFIX) {
            reach
        } else {
            1
        };
        if dist > u64::from(window) {
            continue;
        }
        if consumed.contains(&tx.id) {
            continue;
        }
        let has_matching_posting = index
            .postings_of(tx_idx)
            .iter()
            .any(|p| p.account_id == acct_id && p.amount == amount);
        if has_matching_posting {
            matches.push((
                dist,
                tx.date,
                tx.id.to_string(),
                tx.id,
                tx.payee.clone(),
                source.to_string(),
            ));
        }
    }

    matches.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)).then_with(|| a.2.cmp(&b.2)));
    matches
        .into_iter()
        .next()
        .map(|(_, d, _, id, payee, src)| (id, d, payee, src))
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
