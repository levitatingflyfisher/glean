//! History lines — a year rebuilt from old spreadsheets, where the paying
//! account is unknown and every line is booked against `equity:history`.
//!
//! Under As paid the history account stands in for the household's cash
//! (`glean-kind: history`, or the name `equity:history`), so:
//! - a history expense line is spending and a history income line income;
//! - a ledger of nothing but two-leg history lines reads the same under As
//!   paid and Spread out;
//! - a year-end bridge from history into a live savings or investment
//!   account is a transfer, neither spending nor income;
//! - net worth (assets + liabilities) and tithing are unchanged.

use glean_core::scope::{Basis, Scope};
use glean_core::store::GleanStore;
use rust_decimal_macros::dec;
use tempfile::TempDir;

const ACCOUNTS: &str = "\
account assets:checking
account assets:savings:bank
account assets:retirement:roth-ira
    ; glean-is-budgeted: false
account equity:history
";

const HISTORY: &str = "\
2024-01-15 ! Acme payroll
    ; glean-id: 00000000-0000-4000-b000-000000000001
    income:salary:acme        -$5000.00
    equity:history             $5000.00

2024-02-15 ! Acme payroll
    ; glean-id: 00000000-0000-4000-b000-000000000002
    income:salary:acme        -$5000.00
    equity:history             $5000.00

2024-03-05 ! Grocer
    ; glean-id: 00000000-0000-4000-b000-000000000003
    expenses:food:groceries    $120.00
    equity:history            -$120.00

2024-03-09 ! Power company
    ; glean-id: 00000000-0000-4000-b000-000000000004
    expenses:utilities         $80.00
    equity:history            -$80.00

2024-04-01 ! Tithing
    ; glean-id: 00000000-0000-4000-b000-000000000005
    expenses:giving:tithing    $1000.00
    equity:history            -$1000.00

2024-06-01 ! Roth contribution
    ; glean-id: 00000000-0000-4000-b000-000000000006
    assets:retirement:roth-ira  $7000.00
    equity:history             -$7000.00

2024-12-31 ! History bridge: roth back to its live opening
    ; glean-id: 00000000-0000-4000-b000-000000000007
    assets:retirement:roth-ira  -$7000.00
    equity:history               $7000.00

2024-12-31 ! History bridge: savings back to its live opening
    ; glean-id: 00000000-0000-4000-b000-000000000008
    assets:savings:bank         -$2000.00
    equity:history               $2000.00
";

/// 2025 is a normal live year, with a savings deposit the bridge cancels.
const LIVE: &str = "\
2024-11-02 ! Savings deposit (history)
    ; glean-id: 00000000-0000-4000-b000-000000000009
    assets:savings:bank          $2000.00
    equity:history              -$2000.00

2025-01-05 * Acme payroll
    ; glean-id: 00000000-0000-4000-b000-000000000010
    assets:checking              $4000.00
    income:salary:acme          -$4000.00

2025-01-10 * Grocer
    ; glean-id: 00000000-0000-4000-b000-000000000011
    expenses:food:groceries      $200.00
    assets:checking             -$200.00
";

fn store_with(accounts: &str) -> (TempDir, GleanStore) {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("glean.toml"),
        "[sync]\njournal_dir = \".\"\n\n[tithing]\nbase_accounts = [\"income:salary\"]\nrate = 0.10\n",
    )
    .unwrap();
    std::fs::write(dir.path().join("accounts.journal"), accounts).unwrap();
    std::fs::write(dir.path().join("2024.journal"), HISTORY).unwrap();
    std::fs::write(dir.path().join("2025.journal"), LIVE).unwrap();
    let store = GleanStore::from_dir(dir.path()).unwrap();
    (dir, store)
}

fn store() -> (TempDir, GleanStore) {
    store_with(ACCOUNTS)
}

fn year(y: i32, basis: Basis) -> Scope {
    let from = chrono::NaiveDate::from_ymd_opt(y, 1, 1).unwrap();
    let to = chrono::NaiveDate::from_ymd_opt(y, 12, 31).unwrap();
    Scope { from: Some(from), to: Some(to), basis, ..Scope::default() }
}

#[test]
fn history_lines_count_as_paid_and_match_spread_out() {
    let (_d, s) = store();
    let paid = s.five_numbers_year_scoped(2024, &year(2024, Basis::Paid)).unwrap();
    let spread = s.five_numbers_year_scoped(2024, &year(2024, Basis::Spread)).unwrap();
    assert_eq!(paid.total_income, dec!(10000.00));
    assert_eq!(paid.total_expenses, dec!(1200.00));
    // The roth contribution and both bridges are transfers.
    assert_eq!(paid.big_purchases, dec!(0));
    assert_eq!((paid.total_income, paid.total_expenses), (spread.total_income, spread.total_expenses));
    assert_eq!(paid.net_cash_flow, dec!(8800.00));
}

#[test]
fn every_as_paid_surface_agrees_on_the_history_year() {
    let (_d, s) = store();
    let scope = year(2024, Basis::Paid);
    let t = s.scope_totals(&scope).unwrap();
    assert_eq!((t.income, t.expenses, t.big_purchases), (dec!(10000.00), dec!(1200.00), dec!(0)));
    assert!(t.expense_categories.contains(&("expenses:food:groceries".to_string(), dec!(120.00))), "{:?}", t.expense_categories);

    let months: Vec<String> = (1..=12).map(|m| format!("2024-{m:02}")).collect();
    let flows = s.income_vs_expense_scoped(&months, &scope).unwrap();
    let income: rust_decimal::Decimal = flows.iter().map(|r| r.income).sum();
    let expense: rust_decimal::Decimal = flows.iter().map(|r| r.expense).sum();
    assert_eq!((income, expense), (dec!(10000.00), dec!(1200.00)));

    // Take-home: history income left the history account holding it, as
    // pay leaves checking holding it — so the savings rate means something.
    let th: rust_decimal::Decimal = s.take_home_monthly(&months).unwrap().iter().map(|r| r.take_home).sum();
    assert_eq!(th, dec!(10000.00));
    let rates = s.savings_rates(&months, &scope).unwrap();
    assert_eq!(rates.take_home, dec!(10000.00));
    assert_eq!(rates.spent, dec!(1200.00));
}

#[test]
fn net_worth_and_tithing_are_unchanged_by_history() {
    let (_d, s) = store();
    // Assets + liabilities only: checking 3800; savings and the IRA net to
    // zero after their bridges. equity:history is never in net worth.
    let n = s.five_numbers_year_scoped(2025, &year(2025, Basis::Paid)).unwrap();
    assert_eq!(n.net_worth, dec!(3800.00));
    let n24 = s.five_numbers_year_scoped(2024, &year(2024, Basis::Paid)).unwrap();
    assert_eq!(n24.net_worth, dec!(0));

    // Tithing reads the income statement, as it always has.
    let t = s.tithing_status(2024).unwrap();
    assert_eq!(t.base, dec!(10000.00));
    assert_eq!(t.owed, dec!(1000.00));
    assert_eq!(t.paid, dec!(1000.00));
}

#[test]
fn a_normal_live_year_is_unchanged() {
    let (_d, s) = store();
    let n = s.five_numbers_year_scoped(2025, &year(2025, Basis::Paid)).unwrap();
    assert_eq!((n.total_income, n.total_expenses, n.big_purchases), (dec!(4000.00), dec!(200.00), dec!(0)));
}

#[test]
fn the_kind_tag_makes_any_account_history_and_another_kind_turns_the_name_off() {
    // History under another name, by tag.
    let renamed = ACCOUNTS.replace("account equity:history\n", "account equity:spreadsheets\n    ; glean-kind: history\n");
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("glean.toml"), "[sync]\njournal_dir = \".\"\n").unwrap();
    std::fs::write(dir.path().join("accounts.journal"), &renamed).unwrap();
    std::fs::write(dir.path().join("2024.journal"), HISTORY.replace("equity:history ", "equity:spreadsheets ")).unwrap();
    let s = GleanStore::from_dir(dir.path()).unwrap();
    let n = s.five_numbers_year_scoped(2024, &year(2024, Basis::Paid)).unwrap();
    assert_eq!((n.total_income, n.total_expenses), (dec!(10000.00), dec!(1200.00)));

    // An explicit other kind on `equity:history` switches the name rule off.
    let (_d, s) = store_with(&ACCOUNTS.replace("account equity:history\n", "account equity:history\n    ; glean-kind: property\n"));
    let n = s.five_numbers_year_scoped(2024, &year(2024, Basis::Paid)).unwrap();
    assert_eq!((n.total_income, n.total_expenses), (dec!(0), dec!(0)));
}
