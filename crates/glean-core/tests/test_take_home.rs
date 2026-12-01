//! Usual take-home: what an income transaction leaves in the household's
//! everyday (budgeted) asset accounts, against the gross it was booked at.
//! A paycheck booked as a gross split (taxes, health insurance, 401k, HSA,
//! net to checking) must read as the net, not the gross.

use glean_core::store::GleanStore;
use rust_decimal_macros::dec;
use std::fs;
use tempfile::{tempdir, TempDir};

const JOURNAL: &str = "\
2026-01-15 * Acme Payroll
    income:salary                     -$5000.00
    expenses:taxes:payroll:federal     $900.00
    expenses:taxes:payroll:fica        $300.00
    assets:retirement:sample-401k    $500.00
    assets:hsa                         $100.00
    assets:checking:chase             $3200.00

2026-01-20 * Grocer
    expenses:food:groceries  $120.00
    assets:checking:chase   -$120.00

2026-02-15 * Acme Payroll
    income:salary                     -$5000.00
    expenses:taxes:payroll:federal     $900.00
    expenses:taxes:payroll:fica        $300.00
    assets:retirement:sample-401k    $500.00
    assets:hsa                         $100.00
    assets:checking:chase             $3200.00

2026-02-20 * Savings sweep (transfer: no income, never take-home)
    assets:savings          $1000.00
    assets:checking:chase  -$1000.00

2026-02-28 * Bank interest
    income:interest   -$4.00
    assets:savings     $4.00
";

const ACCOUNTS: &str = "account assets:checking:chase
account assets:savings
account assets:retirement:sample-401k
    ; glean-is-budgeted: false
account assets:hsa
    ; glean-is-budgeted: false
account income:salary
account income:interest
";

fn store() -> (TempDir, GleanStore) {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), "[sync]\njournal_dir = \".\"\ncache_path = \":memory:\"\n").unwrap();
    fs::write(dir.path().join("accounts.journal"), ACCOUNTS).unwrap();
    fs::write(dir.path().join("2026.journal"), JOURNAL).unwrap();
    let s = GleanStore::from_dir(dir.path()).unwrap();
    (dir, s)
}

#[test]
fn a_gross_split_paycheck_takes_home_its_net() {
    let (_d, s) = store();
    let rows = s.take_home_monthly(&["2026-01".to_string()]).unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].month, "2026-01");
    assert_eq!(rows[0].take_home, dec!(3200.00));
    assert_eq!(rows[0].gross, dec!(5000.00));
}

#[test]
fn transfers_never_count_and_income_into_a_budgeted_account_does() {
    let (_d, s) = store();
    let rows = s.take_home_monthly(&["2026-02".to_string()]).unwrap();
    // 3200 net pay + 4 interest into savings; the 1000 sweep has no income leg.
    assert_eq!(rows[0].take_home, dec!(3204.00)); // made-up amount
    assert_eq!(rows[0].gross, dec!(5004.00)); // made-up amount
}

#[test]
fn a_month_with_nothing_is_zero_not_missing() {
    let (_d, s) = store();
    let rows = s.take_home_monthly(&["2026-03".to_string(), "2026-01".to_string()]).unwrap();
    assert_eq!(rows.len(), 2);
    let mar = rows.iter().find(|r| r.month == "2026-03").unwrap();
    assert_eq!(mar.take_home, dec!(0));
    assert_eq!(mar.gross, dec!(0));
}

/// The savings rate both ways, spending counted under the basis. As paid,
/// the paycheck counts its take-home and the payroll taxes were never cash
/// that crossed the boundary; Spread out (the income statement) counts the
/// taxes as spending.
#[test]
fn savings_rate_on_gross_and_on_take_home_follow_the_basis() {
    use glean_core::store::{Basis, SavingsRate, Scope};
    let (_d, s) = store();
    let jan = ["2026-01".to_string()];
    let paid = s.savings_rates(&jan, &Scope::default()).unwrap();
    assert_eq!((paid.gross, paid.take_home, paid.spent), (dec!(5000.00), dec!(3200.00), dec!(120.00)));
    // 401k 500 + HSA 100 were saved before take-home; the 1,200 of taxes
    // were neither kept nor saved.
    assert_eq!(paid.pre_tax_saved, dec!(600.00));
    assert_eq!(paid.on_gross, SavingsRate::Rate { rate: dec!(0.736) });
    assert_eq!(paid.on_take_home, SavingsRate::Rate { rate: dec!(0.9625) });
    // As paid, Five Numbers' own rate is the take-home one: earned is the cash.
    let five = s.five_numbers_scoped(2026, 1, &Scope::default()).unwrap();
    assert_eq!(five.total_income, dec!(3200.00));
    assert_eq!(five.savings_rate, dec!(0.9625));

    let spread = s.savings_rates(&jan, &Scope::default().with_basis(Basis::Spread)).unwrap();
    assert_eq!(spread.spent, dec!(1320.00));
    assert_eq!(spread.on_gross, SavingsRate::Rate { rate: dec!(0.496) });
    assert_eq!(spread.on_take_home, SavingsRate::Rate { rate: dec!(0.5875) });
    let filtered = s.savings_rates(&jan, &Scope::tag("trip:x")).unwrap();
    assert!(matches!(filtered.on_gross, SavingsRate::NotMeaningful { .. }));
}
