use crate::{
    db::queries::get_journal_file,
    error::{GleanError, Result},
    importer::{
        builder::{custom_parser_account, institution_account},
        detector::Institution,
    },
    journal_rewriter::{replace_posting_account, set_transaction_comment, void_transaction},
    models::{config::GleanConfig, transaction::Transaction},
};
use crate::store::{GleanStore, JournalEdit};
use chrono::NaiveDate;
use rust_decimal::Decimal;
use rusqlite::{params, Connection};
use serde::Serialize;
use std::collections::{BTreeSet, HashMap, HashSet};
use uuid::Uuid;

/// A detected transfer pair: one movement recorded twice — two transactions
/// with matching amounts, adjacent dates, the *same* signed account sets and
/// different import provenance, both of which have only balance-sheet
/// (assets/liabilities) postings.
#[derive(Debug, Clone)]
pub struct TransferPair {
    pub tx_a_id: Uuid,
    pub tx_a_journal: String,
    pub tx_b_id: Uuid,
    pub tx_b_journal: String,
    pub amount: Decimal,
}

/// Find unlinked transfer pairs for the given year.
///
/// Candidates: transactions where EVERY posting is to the `assets` or
/// `liabilities` tree, and `transfer_pair IS NULL`.
/// Pairs: two candidates within `window_days` days (inclusive) whose
/// positive-posting sums match, whose signed account sets are equal, and
/// which did not come from the same import file — see the `C:C-08` block on
/// the pairing loop below.
///
/// `window_days` is `[void] window_days` (default 1), widened per-run by
/// `glean void --detect --window`. Card issuers post a payment 2-3 days
/// after the bank debits it, so the default misses real payoff pairs; the
/// candidate query is still ordered by date, so a wide window on a
/// recurring same-amount payment can pair the wrong month's copy — greedy
/// first-match takes the earliest partner within the window, not
/// necessarily the true pair. Detection only *surfaces* candidates, so a
/// wrong pairing here costs a review click, not a write.
///
/// Report `C:C-11`: the candidate filter used to be a deny-list — a transaction
/// was excluded only if some posting matched `income:%` or `expenses:%`.
/// Everything else counted as "balance sheet", so `equity:opening-balances` and
/// any top-level account a user invents slipped through, and two equal opening
/// balances on one day were offered as a transfer. First-run onboarding seeds
/// exactly that shape: a batch of equal, round-number opening balances on one
/// date. The test is now an allow-list. A bare `assets` / `liabilities` with no
/// colon counts as inside the tree, consistent with `A:A-DB-4`.
pub fn detect_transfers(conn: &Connection, year: i32, window_days: u32) -> Result<Vec<TransferPair>> {
    let year_str = year.to_string();

    let mut stmt = conn.prepare(
        "SELECT t.id, t.date, t.journal_file, t.import_file, t.import_source
         FROM transactions t
         WHERE strftime('%Y', t.date) = ?1
           AND t.transfer_pair IS NULL
           AND NOT EXISTS (
               SELECT 1 FROM postings p
               WHERE p.transaction_id = t.id
                 AND NOT (p.account = 'assets'      OR p.account LIKE 'assets:%'
                       OR p.account = 'liabilities' OR p.account LIKE 'liabilities:%')
           )
         ORDER BY t.date",
    )?;

    /// One row of the candidate query, read before the statement borrow is
    /// released and the postings of each candidate are fetched.
    struct Row {
        id: String,
        date: String,
        journal_file: String,
        import_file: Option<String>,
        import_source: Option<String>,
    }

    let rows: Vec<Row> = stmt
        .query_map(params![year_str], |row| {
            Ok(Row {
                id: row.get(0)?,
                date: row.get(1)?,
                journal_file: row.get(2)?,
                import_file: row.get(3)?,
                import_source: row.get(4)?,
            })
        })?
        .filter_map(|r| r.ok())
        .collect();

    struct Candidate {
        id: Uuid,
        date: NaiveDate,
        journal_file: String,
        positive_sum: Decimal,
        /// Accounts holding the positive (debit) side of this transaction.
        positive_accounts: BTreeSet<String>,
        /// Accounts holding the negative (credit) side of this transaction.
        negative_accounts: BTreeSet<String>,
        /// Where this block came from: `glean-import-file`, falling back to
        /// `glean-import-source` when there is no file tag, `None` when the
        /// transaction carries neither (hand-written).
        import_key: Option<String>,
    }

    /// `import_file` if it is a non-empty string, else `import_source` if it is,
    /// else `None`. The empty string counts as unset on both — the cache writes
    /// `NULL`, but the columns are plain `TEXT` and the parser path could deposit
    /// `""` from a bare `; glean-import-file:` line, which names no file.
    fn import_key(import_file: Option<String>, import_source: Option<String>) -> Option<String> {
        import_file
            .filter(|s| !s.is_empty())
            .or_else(|| import_source.filter(|s| !s.is_empty()))
    }

    let mut pstmt =
        conn.prepare("SELECT account, amount FROM postings WHERE transaction_id = ?1")?;

    let mut candidates: Vec<Candidate> = Vec::new();
    for row in rows {
        let Row { id: id_str, date: date_str, journal_file, import_file, import_source } = row;
        let id = match id_str.parse::<Uuid>() {
            Ok(u) => u,
            Err(_) => continue,
        };
        let date = match NaiveDate::parse_from_str(&date_str, "%Y-%m-%d") {
            Ok(d) => d,
            Err(_) => continue,
        };

        // Sum of positive postings = the "amount" of this transfer leg; the
        // accounts on each side are what identifies two blocks as the same
        // movement (C:C-08).
        let postings: Vec<(String, Decimal)> = pstmt
            .query_map(params![id_str], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })?
            .filter_map(|r| r.ok())
            .filter_map(|(acct, amt)| amt.parse::<Decimal>().ok().map(|d| (acct, d)))
            .collect();

        let mut positive_sum = Decimal::ZERO;
        let mut positive_accounts = BTreeSet::new();
        let mut negative_accounts = BTreeSet::new();
        for (account, amount) in postings {
            if amount > Decimal::ZERO {
                positive_sum += amount;
                positive_accounts.insert(account);
            } else if amount < Decimal::ZERO {
                negative_accounts.insert(account);
            }
        }

        if positive_sum == Decimal::ZERO {
            continue; // skip transactions with no positive postings
        }

        candidates.push(Candidate {
            id,
            date,
            journal_file,
            positive_sum,
            positive_accounts,
            negative_accounts,
            import_key: import_key(import_file, import_source),
        });
    }

    let mut pairs: Vec<TransferPair> = Vec::new();
    let mut used = std::collections::HashSet::<usize>::new();

    for i in 0..candidates.len() {
        if used.contains(&i) {
            continue;
        }
        for j in (i + 1)..candidates.len() {
            if used.contains(&j) {
                continue;
            }
            let a = &candidates[i];
            let b = &candidates[j];

            let days_diff = (a.date - b.date).num_days().abs();
            if days_diff > window_days as i64 {
                continue;
            }
            if a.positive_sum != b.positive_sum {
                continue;
            }
            // C:C-08 — the two blocks must be the *same* movement written twice,
            // and must not both come from the same statement.
            //
            // A glean transfer pair exists for one movement that arrived in two
            // statement files (`docs/standing-decisions-2026-08.md` §C4). Once the
            // user categorises each side's `*:uncategorized` offset to its
            // counterparty, the two blocks are byte-identical under double-entry —
            // `liabilities:credit:amex +500 / assets:checking -500` whichever
            // statement it came from. So the account test is *equality* of the
            // signed sets, not complementarity: requiring the legs to be opposite
            // (the predicate `ffd9602` shipped) rejected exactly the real pair and
            // accepted two contradictory blocks instead. Equality also stops two
            // distinct same-day, same-amount movements chaining on a shared
            // account (checking → savings and savings → brokerage).
            if a.positive_accounts != b.positive_accounts
                || a.negative_accounts != b.negative_accounts
            {
                continue;
            }
            // Provenance is what separates one movement seen twice from one
            // statement imported twice. Two identical blocks from the same import
            // file are a double-count for `importer/duplicates.rs`, not a
            // transfer, and stamping them `glean-transfer-pair` would make the
            // duplicate read as reviewed. Exact byte equality of the key — not
            // `LIKE`, unlike the account predicates above. A block with no import
            // metadata is hand-written and has nothing to compare, so it passes.
            if let (Some(key_a), Some(key_b)) = (&a.import_key, &b.import_key) {
                if key_a == key_b {
                    continue;
                }
            }

            // Greedy first-match: takes the first candidate within the window.
            // If multiple transactions share the same amount on the same day, only the
            // first pair is linked; the rest remain unmatched.
            pairs.push(TransferPair {
                tx_a_id: a.id,
                tx_a_journal: a.journal_file.clone(),
                tx_b_id: b.id,
                tx_b_journal: b.journal_file.clone(),
                amount: a.positive_sum,
            });
            used.insert(i);
            used.insert(j);
            break;
        }
    }

    Ok(pairs)
}

/// The `glean-transfer-pair` uuid already on `tx_id`, or `None` when it is
/// unlinked. Errors if `tx_id` is not in the cache.
fn existing_transfer_pair(conn: &Connection, tx_id: Uuid) -> Result<Option<String>> {
    let pair: Option<String> = conn.query_row(
        "SELECT transfer_pair FROM transactions WHERE id = ?1",
        params![tx_id.to_string()],
        |row| row.get(0),
    )?;
    Ok(pair.filter(|s| !s.is_empty()))
}

/// Link two transactions as a transfer pair:
/// 1. Rewrite both journal files with `; glean-transfer-pair: <uuid>`.
/// 2. Update the SQLite cache.
///
/// Report `C:C-09`: this used to validate nothing. `link_transfer(a, a)`
/// returned `Ok(())` and left a pair uuid on a transaction no other transaction
/// shares — a permanent one-legged "transfer" in the plain-text journal, which
/// VISION.md calls the single source of truth. Re-linking an already-paired
/// transaction likewise overwrote its tag with no warning, orphaning its former
/// partner; there is no unlink, so either mistake could only be corrected by
/// hand-editing the file. Both are refused now, before anything is written.
///
/// WP-31: both journals now go through `GleanStore`'s write primitive as a
/// single all-or-nothing rewrite. The comment above this function used to
/// concede an "irreducible window" between the two renames, in which journal A
/// carried the pair uuid and journal B did not. It was not irreducible — it was
/// the cost of transforming each file just before writing it. Both transforms
/// now run in memory first, so a rewrite B refuses leaves A untouched. The
/// remaining window is two atomic renames under one lock: a crash between them
/// can still leave a half-linked pair, which is cosmetic and re-linkable, but a
/// *refusal* can no longer leave anything behind at all.
pub fn link_transfer(store: &mut GleanStore, tx_a_id: Uuid, tx_b_id: Uuid) -> Result<()> {
    if tx_a_id == tx_b_id {
        return Err(GleanError::ValidationError(
            "cannot link a transaction to itself".into(),
        ));
    }

    let journal_a = get_journal_file(store.conn(), tx_a_id)?;
    let journal_b = get_journal_file(store.conn(), tx_b_id)?;

    // Refuse, rather than silently re-pair: the former partner would be left
    // holding a pair uuid nothing else shares.
    for id in [tx_a_id, tx_b_id] {
        if let Some(existing) = existing_transfer_pair(store.conn(), id)? {
            return Err(GleanError::ValidationError(format!(
                "transaction {id} is already part of transfer pair {existing}"
            )));
        }
    }

    let pair_uuid = Uuid::new_v4();
    let pair_str = pair_uuid.to_string();

    let (a_tag, b_tag) = (pair_str.clone(), pair_str.clone());
    store.rewrite_journals(vec![
        JournalEdit::new(&journal_a).then(move |text| {
            set_transaction_comment(text, tx_a_id, "glean-transfer-pair", &a_tag)
        }),
        JournalEdit::new(&journal_b).then(move |text| {
            set_transaction_comment(text, tx_b_id, "glean-transfer-pair", &b_tag)
        }),
    ])?;

    // Update SQLite cache
    store.conn().execute(
        "UPDATE transactions SET transfer_pair = ?1 WHERE id = ?2",
        params![pair_str, tx_a_id.to_string()],
    )?;
    store.conn().execute(
        "UPDATE transactions SET transfer_pair = ?1 WHERE id = ?2",
        params![pair_str, tx_b_id.to_string()],
    )?;

    Ok(())
}

// ── duplicates ───────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum DuplicateKind {
    /// Both copies are fully categorized balance-sheet blocks — the pair
    /// `detect_transfers` already finds.
    Categorized,
    /// One copy is still pending with a `*:uncategorized` offset; the other is
    /// a categorized transfer sharing its institution leg.
    OneSided,
}

/// One movement recorded twice, with the side the policy says to void. Spec §4.
#[derive(Debug, Clone, Serialize)]
pub struct DuplicatePair {
    pub keep: Uuid,
    pub void: Uuid,
    pub amount: Decimal,
    /// The earlier of `keep_date` / `void_date` — unchanged by the
    /// configurable window; kept for callers that only want one date.
    pub date: NaiveDate,
    pub keep_date: NaiveDate,
    pub void_date: NaiveDate,
    pub keep_payee: String,
    pub void_payee: String,
    pub keep_account: String,
    pub void_account: String,
    pub kind: DuplicateKind,
    /// The survivor's `*:uncategorized` offset will be moved here (OneSided,
    /// inverted preference).
    pub survivor_recat: Option<String>,
    /// Why this pair must not be voided automatically; None = actionable.
    pub blocker: Option<String>,
}

/// Lower sorts first = kept. Listed accounts by position; then assets before
/// liabilities before anything else; then the name — always a decision.
pub fn keep_rank(account: &str, precedence: &[String]) -> (usize, u8, String) {
    let pos = precedence.iter().position(|a| a == account).unwrap_or(precedence.len());
    let tree = if is_balance_sheet_tree(account, "assets") {
        0
    } else if is_balance_sheet_tree(account, "liabilities") {
        1
    } else {
        2
    };
    (pos, tree, account.to_string())
}

/// `account` is `root` itself or sits under it. A bare `assets` / `liabilities`
/// with no colon counts as inside the tree, consistent with `A:A-DB-4`. The
/// prefix test is on a whole segment: `assetsomething` is not in `assets`.
fn is_balance_sheet_tree(account: &str, root: &str) -> bool {
    account
        .strip_prefix(root)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with(':'))
}

/// Assets or liabilities — the same allow-list `detect_transfers`' candidate
/// query applies in SQL.
fn is_balance_sheet(account: &str) -> bool {
    is_balance_sheet_tree(account, "assets") || is_balance_sheet_tree(account, "liabilities")
}

/// The account a statement's rows are booked to, from its `glean-import-source`
/// (`<slug>-csv` / `<slug>-pdf`): the `[import.accounts]` override, a custom
/// parser's account, or the built-in default.
///
/// Tried on the raw source first, then on the suffix-stripped slug. The order
/// matters for the PDF institutions: `FidelityPdf` and `CapitalOnePdf` have
/// `slug() == import_source()` (`fidelity-pdf`, `capital-one-pdf`) and book to a
/// *different* account than their CSV namesakes, so stripping `-pdf` first would
/// resolve `fidelity-pdf` to `assets:retirement:fidelity` when those rows
/// actually landed in `assets:investments:fidelity` — and would miss an
/// `[import.accounts]` override keyed on the `-pdf` slug entirely.
fn account_for_import_source(source: &str, config: &GleanConfig) -> Option<String> {
    let stripped = source
        .strip_suffix("-csv")
        .or_else(|| source.strip_suffix("-pdf"))
        .unwrap_or(source);
    for key in [source, stripped] {
        if let Some(acct) = config.import.accounts.get(key) {
            return Some(acct.clone());
        }
        if let Some(custom) = config.import.custom_parsers.iter().find(|c| c.slug == key) {
            return Some(custom_parser_account(custom, &config.import));
        }
        if let Some(inst) = Institution::from_slug(key) {
            return Some(institution_account(&inst, &config.import));
        }
    }
    None
}

/// Where this block came from: `glean-import-file`, falling back to
/// `glean-import-source`, `None` when it carries neither (hand-written).
fn tx_import_key(tx: &Transaction) -> Option<String> {
    tx.import_file
        .clone()
        .filter(|s| !s.is_empty())
        .or_else(|| tx.import_source.clone().filter(|s| !s.is_empty()))
}

/// One copy of a movement, reduced to what the keep policy ranks it on.
struct Side {
    id: Uuid,
    account: String,
    payee: String,
    date: NaiveDate,
}

/// Apply the keep policy to two sides. Total by construction: when both sides
/// book from the same account there is nothing to prefer, so the pair carries a
/// `blocker` and `void_duplicate` will refuse it — but it is still *reported*,
/// because a self-cancelling block is a real problem the user must see.
fn decide(
    a: Side,
    b: Side,
    amount: Decimal,
    kind: DuplicateKind,
    prec: &[String],
    recat_if_keep_b: Option<String>,
    recat_if_keep_a: Option<String>,
) -> DuplicatePair {
    let blocker = if a.account == b.account {
        Some(format!(
            "both sides book from {} — categorize the offset instead of voiding",
            a.account
        ))
    } else {
        None
    };
    let keep_a = keep_rank(&a.account, prec) <= keep_rank(&b.account, prec);
    let (keep, void, recat) = if keep_a {
        (a, b, recat_if_keep_a)
    } else {
        (b, a, recat_if_keep_b)
    };
    DuplicatePair {
        amount,
        date: keep.date.min(void.date),
        keep_date: keep.date,
        void_date: void.date,
        keep_payee: keep.payee,
        void_payee: void.payee,
        keep_account: keep.account,
        void_account: void.account,
        keep: keep.id,
        void: void.id,
        kind,
        survivor_recat: recat,
        blocker,
    }
}

/// Every movement `year` records twice, each candidate consumed at most once.
///
/// Two shapes, in order. (a) Both copies fully categorized — exactly the pairs
/// `detect_transfers` already finds, ranked by the keep policy. (b) One copy
/// still pending on a `*:uncategorized` offset beside a categorized transfer
/// carrying the *same signed* amount on the shared institution account; the
/// signed test is what keeps a $500 payment from matching a $500 refund.
///
/// Two blocks from the same statement are never a pair — that is a double
/// import for `importer/duplicates.rs`, not one movement seen twice. That
/// module's own `find_duplicates()` is a separate ±1-day detector that runs
/// at import time and suppresses rows before they are written — it is
/// out of scope here, which surfaces candidates and never writes.
pub fn detect_duplicates(store: &GleanStore, year: i32, window_days: u32) -> Result<Vec<DuplicatePair>> {
    let conn = store.conn();
    let config = store.get_config();
    let prec = &config.void.keep_precedence;
    let all = store.export_transactions(Some(year), None)?;
    let by_id: HashMap<Uuid, &Transaction> = all.iter().map(|t| (t.id, t)).collect();
    let mut out = Vec::new();
    let mut used: HashSet<Uuid> = HashSet::new();

    // (a) both sides categorized — the existing detector's pairs.
    for p in detect_transfers(conn, year, window_days)? {
        let (Some(ta), Some(tb)) = (by_id.get(&p.tx_a_id), by_id.get(&p.tx_b_id)) else {
            continue;
        };
        let acct = |t: &Transaction| {
            t.import_source.as_deref().and_then(|s| account_for_import_source(s, config))
        };
        // Hand-written blocks carry no provenance, so there is no institution
        // account to rank them on — leave them to `link_transfer`.
        //
        // This also swallows a *genuine* pair whose `glean-import-source` names
        // a `[[import.custom_parser]]` since deleted from glean.toml: the slug
        // resolves to nothing, so the pair goes unreported until that parser
        // entry is restored. Reporting it with a guessed account would be worse
        // — the keep policy ranks on exactly this account, so a guess decides
        // which side of the user's money survives.
        let (Some(aa), Some(ab)) = (acct(ta), acct(tb)) else { continue };
        let side = |t: &Transaction, account: String| Side {
            id: t.id,
            account,
            payee: t.payee.clone(),
            date: t.date,
        };
        used.insert(ta.id);
        used.insert(tb.id);
        out.push(decide(
            side(ta, aa),
            side(tb, ab),
            p.amount,
            DuplicateKind::Categorized,
            prec,
            None,
            None,
        ));
    }

    // (b) one side still `*:uncategorized`, pending; the other a categorized
    // transfer. `used` is consulted in the loop body, not in a filter closure —
    // a closure would hold a borrow of it across the inserts below.
    for b in &all {
        if b.reviewed || b.postings.len() != 2 || used.contains(&b.id) {
            continue;
        }
        if !b.postings.iter().any(|p| p.account.ends_with(":uncategorized")) {
            continue;
        }
        let Some(inst) = b
            .postings
            .iter()
            .find(|p| !p.account.ends_with(":uncategorized") && is_balance_sheet(&p.account))
        else {
            continue;
        };
        for a in &all {
            if a.id == b.id || used.contains(&a.id) || a.postings.len() != 2 {
                continue;
            }
            // Pass (a) inherits this exclusion from `detect_transfers`' SQL; a
            // linked pair is already resolved and must not be re-offered as a
            // partner for a third row.
            if a.transfer_pair.is_some() {
                continue;
            }
            if (a.date - b.date).num_days().abs() > window_days as i64 {
                continue;
            }
            if !a.postings.iter().all(|p| is_balance_sheet(&p.account)) {
                continue;
            }
            // Same *signed* amount on the shared account: `|amount|` would pair
            // a charge with its refund.
            let Some(shared) = a
                .postings
                .iter()
                .find(|p| p.account == inst.account && p.amount == inst.amount)
            else {
                continue;
            };
            // A's leg that is *not* the shared one. If A has no such leg — both
            // its postings on the shared account, the self-cancelling shape —
            // the match is dropped here rather than reported.
            //
            // So a `OneSided` pair never carries a `blocker`: the two sides
            // handed to `decide` below are this non-shared leg and the shared
            // account itself, which by this very test can never be equal. Only
            // `Categorized` pairs (pass (a), where both accounts come from
            // import provenance and may coincide) can be blocked.
            let Some(other) = a.postings.iter().find(|p| p.account != shared.account) else {
                continue;
            };
            if let (Some(ka), Some(kb)) = (tx_import_key(a), tx_import_key(b)) {
                if ka == kb {
                    continue;
                }
            }
            let sa = Side {
                id: a.id,
                account: other.account.clone(),
                payee: a.payee.clone(),
                date: a.date,
            };
            let sb = Side {
                id: b.id,
                account: inst.account.clone(),
                payee: b.payee.clone(),
                date: b.date,
            };
            let amount = inst.amount.abs();
            // Keep B (the uncategorized side) ⇒ its offset must become A's
            // institution account, or voiding A turns a double count into a
            // phantom expense.
            out.push(decide(
                sa,
                sb,
                amount,
                DuplicateKind::OneSided,
                prec,
                Some(other.account.clone()),
                None,
            ));
            used.insert(a.id);
            used.insert(b.id);
            break;
        }
    }

    out.sort_by_key(|x| (x.date, x.amount));
    Ok(out)
}

/// The journal edits one pair needs, resolved against the current cache: the
/// void of the redundant copy, and — when the policy kept the uncategorized
/// side — the move of the survivor's offset.
///
/// Factored out of `void_duplicate` so the single-pair and batch paths cannot
/// drift. `all` is the caller's one export; it is only read when the pair
/// carries a `survivor_recat`, so a batch of plain voids never loads it.
fn duplicate_edits(
    store: &GleanStore,
    pair: &DuplicatePair,
    all: &[Transaction],
    date: NaiveDate,
) -> Result<Vec<JournalEdit>> {
    // Resolve the survivor's move first: it can fail, and nothing should be
    // queued behind a failure.
    let recat = match &pair.survivor_recat {
        None => None,
        Some(to) => {
            let journal_k = get_journal_file(store.conn(), pair.keep)?;
            let keep_tx = all.iter().find(|t| t.id == pair.keep).ok_or_else(|| {
                GleanError::NotFound(format!("transaction {} not found", pair.keep))
            })?;
            let from = keep_tx
                .postings
                .iter()
                .find(|p| p.account.ends_with(":uncategorized"))
                .map(|p| p.account.clone())
                .ok_or_else(|| {
                    GleanError::ValidationError(
                        "survivor has no uncategorized offset to move".into(),
                    )
                })?;
            Some((journal_k, from, to.clone()))
        }
    };

    // The marker is the audit trail for the *whole* write. `glean unvoid`
    // uncomments the block it names and nothing else, so when this write also
    // moved the survivor's offset, the move is recorded here — one free-text
    // line — or the person undoing has no record that it happened.
    let reason = match &recat {
        Some((_, from, to)) => {
            format!("duplicate of {}; survivor offset {from} -> {to}", pair.keep)
        }
        None => format!("duplicate of {}", pair.keep),
    };
    let journal_v = get_journal_file(store.conn(), pair.void)?;
    let (vid, jv) = (pair.void, journal_v.clone());
    let mut edits = vec![JournalEdit::new(&journal_v)
        .then(move |t| void_transaction(t, vid, date, &reason, &jv))];

    if let Some((journal_k, from, to)) = recat {
        let kid = pair.keep;
        edits.push(
            JournalEdit::new(&journal_k).then(move |t| replace_posting_account(t, kid, &from, &to)),
        );
    }
    Ok(edits)
}

/// Void `pair.void` (reason `duplicate of <keep>`), and — when the policy kept
/// the uncategorized side — move the survivor's offset in the same write.
///
/// Both edits are composed into one `rewrite_journals` call, so a refusal on
/// either leaves the journals exactly as they were: the ledger never holds a
/// voided copy whose survivor is still pointing at `*:uncategorized`.
pub fn void_duplicate(store: &mut GleanStore, pair: &DuplicatePair) -> Result<()> {
    void_duplicates(store, std::slice::from_ref(pair)).map(|_| ())
}

/// Apply a whole reviewed preview — every pair voided in ONE write, or none of
/// them.
///
/// `--detect` used to loop `void_duplicate` over its list. That gave the user
/// three separate defects: a refusal on the fifth pair left the first four
/// already written to disk while the run reported failure and printed no
/// count; each iteration rebuilt the cache; and every iteration after the
/// first acted on `DuplicatePair` data computed against a cache that the
/// previous iteration had already invalidated.
///
/// So: refuse the whole list up front if any pair carries a `blocker` (the
/// same refusal `void_duplicate` always made, hoisted out of the loop —
/// nothing is written, not even for the pairs that were fine); compose every
/// pair's edits into one `rewrite_journals`, which merges same-file edits and
/// runs every transform in memory before writing anything; then rebuild the
/// cache once. The GUI keeps `void_duplicate`, which is this with one pair.
pub fn void_duplicates(store: &mut GleanStore, pairs: &[DuplicatePair]) -> Result<usize> {
    for pair in pairs {
        if let Some(why) = &pair.blocker {
            return Err(GleanError::ValidationError(format!(
                "not voiding {}: {why}",
                pair.void
            )));
        }
    }
    if pairs.is_empty() {
        return Ok(0);
    }
    let date = chrono::Local::now().date_naive();
    let all = if pairs.iter().any(|p| p.survivor_recat.is_some()) {
        store.export_transactions(None, None)?
    } else {
        Vec::new()
    };
    let mut edits: Vec<JournalEdit> = Vec::new();
    for pair in pairs {
        edits.extend(duplicate_edits(store, pair, &all, date)?);
    }
    store.rewrite_journals(edits)?;
    store.rebuild_cache()?;
    Ok(pairs.len())
}
