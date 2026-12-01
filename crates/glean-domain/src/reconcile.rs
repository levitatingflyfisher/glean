//! Account reconciliation using native hledger balance assertions (`GL-10`).
//!
//! End-of-statement reconciliation writes a standard hledger zero-posting
//! balance assertion checkpoint:
//! ```text
//! 2026-04-30 * Reconciliation
//!     ; glean-id: <uuid>
//!     assets:checking:chase                        $0.00 = $1250.00
//! ```
//! `hledger check` automatically verifies every reconciliation checkpoint, and
//! [`crate::index::LedgerIndex::list_reconciliations`] reads native
//! `Posting.balance_assertion` first while retaining legacy
//! `; reconciled-balance:<balance>` tags as a read-only fallback for existing
//! journals.

use crate::error::{GleanError, Result};
use crate::validation::format_amount;
use crate::index::LedgerIndex;
use chrono::NaiveDate;
use rust_decimal::Decimal;
use uuid::Uuid;

/// Outcome of a successful `reconcile_account` call.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct ReconciliationResult {
    pub account: String,
    pub date: NaiveDate,
    pub balance: Decimal,
    pub marker_id: Uuid,
}

/// How many days after the statement date [`ReconcileCheck::after`] looks.
pub const AFTER_WINDOW_DAYS: i64 = 7;

/// One transaction a reconciliation diagnosis points at.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct ReconcileRow {
    pub id: Uuid,
    pub date: NaiveDate,
    pub payee: String,
    pub amount: Decimal,
    pub reviewed: bool,
    pub explains: bool,
}

/// Read-only comparison behind `glean reconcile`.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct ReconcileCheck {
    pub account: String,
    pub as_of: NaiveDate,
    pub ledger: Decimal,
    pub statement: Decimal,
    pub difference: Decimal,
    pub matches: bool,
    pub last: Option<(NaiveDate, Decimal)>,
    pub pending: Vec<ReconcileRow>,
    pub after: Vec<ReconcileRow>,
    pub same_amount: Vec<ReconcileRow>,
}

/// Payee assigned to every reconciliation marker.
pub const MARKER_PAYEE: &str = "Reconciliation";

/// Legacy posting-tag prefix retained for read-only backwards compatibility.
pub const BALANCE_TAG_PREFIX: &str = "reconciled-balance:";

/// Sum of every posting to `account` and its subtree dated on or before `as_of`
/// in hledger native sign convention, via [`LedgerIndex::account_balance_as_of`].
pub fn compute_journal_balance(
    index: &LedgerIndex,
    account: &str,
    as_of: NaiveDate,
) -> Result<Decimal> {
    Ok(index.account_balance_as_of(account, as_of))
}

/// Build the native hledger balance-assertion marker transaction text.
///
/// Format:
/// ```text
/// 2026-04-30 * Reconciliation
///     ; glean-id: <uuid>
///     <account>                                    $0.00 = <balance>
///
/// ```
pub fn format_marker_transaction(
    id: Uuid,
    date: NaiveDate,
    account: &str,
    balance: Decimal,
) -> String {
    let bal_str = format_amount(balance);
    let mut out = String::new();
    out.push_str(&format!("{} * {}\n", date.format("%Y-%m-%d"), MARKER_PAYEE));
    out.push_str(&format!("    ; glean-id: {}\n", id));
    out.push_str(&format!("    {:<43}  $0.00 = {}\n", account, bal_str));
    out.push('\n');
    out
}

pub fn mismatch_error(
    account: &str,
    journal: Decimal,
    expected: Decimal,
) -> GleanError {
    let off_by = journal - expected;
    GleanError::ValidationError(format!(
        "Journal balance ${journal} does not match statement ${expected} \
         for {account} - off by ${off_by}"
    ))
}
