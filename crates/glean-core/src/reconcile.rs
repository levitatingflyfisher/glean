//! Phase 5b — account reconciliation.
//!
//! End-of-statement reconciliation. The user compares the journal balance for
//! a single account against the actual statement balance. If they match, a
//! "marker" transaction is written to the journal that records the balance
//! as of a date; future reconciliations only need to diff since the last
//! marker, rather than re-summing from journal epoch.
//!
//! ## Marker syntax
//!
//! Two candidate syntaxes were considered:
//!
//! 1. **Zero-amount posting + inline tag** (chosen):
//!    ```text
//!    2026-04-30 * Reconciliation
//!        ; glean-id: <uuid>
//!        assets:checking:chase            $0.00  ; reconciled-balance:1250.00
//!    ```
//!
//! 2. **Balance-assertion syntax** (`<account>  0 = <balance>`) — hledger's
//!    native way of pinning a running balance.
//!
//! The balance-assertion form was rejected because the existing journal parser
//! (`parser/journal.rs::add_posting`) joins everything after the account into
//! a single amount string via `parts[1..].join("")`. `0=1250.00` then fails
//! `Decimal::from_str` and the whole file refuses to parse. Teaching the
//! parser to understand `=` would be a meaningful surface-area change for
//! marginal round-trip benefit.
//!
//! The zero-amount form round-trips through the existing parser unmodified:
//! `parts[1..].join("")` produces `"$0.00"` (or `"0"`), which `parse_amount`
//! normalizes to `Decimal::ZERO`; the `reconciled-balance:<balance>` posting
//! tag passes `validate_tag`'s one-colon / no-whitespace / no-`;,` rule and
//! is captured in the SQLite `posting_tags` cache. The marker account is
//! captured via the posting's `account` column, which lets `last_reconciliation`
//! join `posting_tags` → `postings` → `transactions` without any schema
//! changes or new `GleanMeta` variants.
//!
//! The zero-amount posting has no effect on any sum — so `compute_journal_balance`
//! still returns the correct balance whether or not any markers are present
//! between the queried date and the journal epoch.

use crate::error::{GleanError, Result};
use chrono::NaiveDate;
use rusqlite::Connection;
use rust_decimal::Decimal;
use std::str::FromStr;
use uuid::Uuid;

/// Outcome of a successful `reconcile_account` call. Returned to the caller
/// (GUI / CLI) so it can display a confirmation without re-reading the journal.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct ReconciliationResult {
    /// The account that was reconciled (fully-qualified, e.g. `assets:checking:chase`).
    pub account:   String,
    /// The statement date the reconciliation is anchored to.
    pub date:      NaiveDate,
    /// The reconciled balance (hledger sign convention: assets positive, liabilities negative).
    pub balance:   Decimal,
    /// `glean-id` of the marker transaction that was written to the journal.
    pub marker_id: Uuid,
}

/// How many days after the statement date [`ReconcileCheck::after`] looks.
/// A bank's statement can carry a row the ledger dates a few days later
/// (posting date vs transaction date); a week covers every lag seen so far.
pub const AFTER_WINDOW_DAYS: i64 = 7;

/// One transaction a reconciliation diagnosis points at.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct ReconcileRow {
    pub id:       Uuid,
    pub date:     NaiveDate,
    pub payee:    String,
    /// What the row changed the account (tree) by — raw, hledger sign.
    pub amount:   Decimal,
    pub reviewed: bool,
    /// This row alone accounts for the whole difference: removing it (a row
    /// in the balance) or counting it (a row just after the date) would make
    /// the ledger agree with the statement.
    pub explains: bool,
}

/// The read-only comparison behind `glean reconcile`: the ledger's balance
/// against a statement's, and — when they differ — the rows most likely to
/// be why. Every amount is raw (hledger sign: a card you owe on is negative);
/// surfaces turn it to the household side with
/// [`crate::household::AccountBalanceView`].
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct ReconcileCheck {
    pub account:    String,
    pub as_of:      NaiveDate,
    /// The ledger's balance of the account tree on `as_of`.
    pub ledger:     Decimal,
    /// The statement balance the caller supplied.
    pub statement:  Decimal,
    /// `ledger − statement`; zero when they agree.
    pub difference: Decimal,
    pub matches:    bool,
    /// The latest reconciliation marker, if any: `(date, balance)`.
    pub last:       Option<(NaiveDate, Decimal)>,
    /// Pending (`!`) rows on the account dated on or before `as_of` and after
    /// the last marker — entries nobody has checked yet.
    pub pending:    Vec<ReconcileRow>,
    /// Rows on the account dated in the [`AFTER_WINDOW_DAYS`] after `as_of`:
    /// not in the ledger's balance, possibly in the statement's.
    pub after:      Vec<ReconcileRow>,
    /// Rows in the balance (after the last marker) whose amount is exactly
    /// the difference — the duplicate or misdated row, when there is one.
    /// Pending rows that qualify are listed under `pending` instead.
    pub same_amount: Vec<ReconcileRow>,
}

/// Payee assigned to every reconciliation marker. Well-known so the store
/// can recognize markers without a dedicated schema column.
pub const MARKER_PAYEE: &str = "Reconciliation";

/// Prefix on the posting-tag that carries the reconciled balance.
/// Full tag format: `reconciled-balance:<decimal>`.
pub const BALANCE_TAG_PREFIX: &str = "reconciled-balance:";

/// Sum of every posting to `account` **and its subtree** dated on or before
/// `as_of`, in the account's native sign convention (assets/expenses positive,
/// liabilities/income negative).
///
/// Tree semantics, matching hledger's `bal <acct>` and glean's own
/// `sum_postings_by_prefix_monthly`. Report `C:C-04`: the predicate used to be
/// `p.account = ?1` alone, so reconciling `assets:checking` saw none of
/// `assets:checking:chase` — and a parent with no direct postings of its own
/// (the usual case in a real journal) reconciled against zero, making every
/// statement balance a mismatch.
///
/// The `':'` in the LIKE pattern is what makes this a segment match rather than
/// a string prefix: `assets:checkingX` is a different account, not a child.
///
/// TEXT amounts are pulled from SQLite and summed via `Decimal::from_str` —
/// never via `CAST(amount AS REAL)`, which silently quantizes cents to floats.
/// Rows whose amount fails to parse are skipped (not an error) to match the
/// resilience already shown in `db::queries::sum_postings_for_month`.
pub fn compute_journal_balance(
    conn:    &Connection,
    account: &str,
    as_of:   NaiveDate,
) -> Result<Decimal> {
    let mut stmt = conn.prepare(
        "SELECT p.amount
         FROM postings p
         JOIN transactions t ON p.transaction_id = t.id
         WHERE (p.account = ?1 OR p.account LIKE ?1 || ':%')
           AND t.date <= ?2",
    )?;
    let amounts: Vec<String> = stmt
        .query_map(
            rusqlite::params![account, as_of.format("%Y-%m-%d").to_string()],
            |r| r.get::<_, String>(0),
        )?
        .filter_map(|r| r.ok())
        .collect();

    Ok(amounts
        .iter()
        .filter_map(|s| Decimal::from_str(s).ok())
        .sum())
}

/// Build the marker transaction text to append to a journal file.
///
/// Format (byte-for-byte stable — used by `GleanStore::reconcile_account` and
/// by tests that assert round-trip behavior):
/// ```text
/// 2026-04-30 * Reconciliation
///     ; glean-id: <uuid>
///     <account>                                    $0.00  ; reconciled-balance:<balance>
///
/// ```
///
/// Trailing blank line is load-bearing: it terminates the transaction block
/// for the parser even when the existing file does not end with a newline.
pub fn format_marker_transaction(
    id:      Uuid,
    date:    NaiveDate,
    account: &str,
    balance: Decimal,
) -> String {
    let rounded = balance.round_dp(2);
    let mut out = String::new();
    out.push_str(&format!("{} * {}\n", date.format("%Y-%m-%d"), MARKER_PAYEE));
    out.push_str(&format!("    ; glean-id: {}\n", id));
    out.push_str(&format!(
        "    {:<43}  $0.00  ; {}{}\n",
        account, BALANCE_TAG_PREFIX, rounded
    ));
    out.push('\n');
    out
}

/// Validation error formatter: used by `GleanStore::reconcile_account` on
/// balance mismatch. Lives here (not inline in the store) so the exact
/// diagnostic text can be asserted in tests without cross-module coupling.
pub(crate) fn mismatch_error(
    account:  &str,
    journal:  Decimal,
    expected: Decimal,
) -> GleanError {
    let off_by = journal - expected;
    GleanError::ValidationError(format!(
        "Journal balance ${journal} does not match statement ${expected} \
         for {account} — off by ${off_by}"
    ))
}
