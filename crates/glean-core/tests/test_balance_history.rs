//! The Balance sheet's value over time: each account and the totals at the
//! end of each month, from the household's side, value marks included.

use glean_core::scope::{Basis, Scope};
use glean_core::store::GleanStore;
use rust_decimal_macros::dec;

const ACCOUNTS: &str = "\
account assets:checking
account liabilities:credit:visa
account assets:vehicle:civic
    ; glean-is-budgeted: false
account assets:shoebox
    ; glean-is-trackable: false
";

const JOURNAL: &str = "\
2026-01-05 * Payroll
    assets:checking  $5000.00
    income:salary  -$5000.00

2026-01-20 * Valley Auto
    assets:vehicle:civic  $4000.00  ; life: 8y
    assets:checking  -$4000.00

2026-02-10 * Market
    expenses:food  $300.00
    liabilities:credit:visa  -$300.00

2026-02-28 * Value mark
    expenses:auto:depreciation  $700.00
    assets:vehicle:civic  -$700.00

2026-03-02 * Cash in the shoebox
    assets:shoebox  $50.00
    assets:checking  -$50.00

2026-03-25 * Card payment, and then some
    liabilities:credit:visa  $320.00
    assets:checking  -$320.00
";

fn store() -> (tempfile::TempDir, GleanStore) {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("glean.toml"), "[sync]\njournal_dir = \".\"\n").unwrap();
    std::fs::write(dir.path().join("accounts.journal"), ACCOUNTS).unwrap();
    std::fs::write(dir.path().join("2026.journal"), JOURNAL).unwrap();
    let s = GleanStore::from_dir(dir.path()).unwrap();
    (dir, s)
}

fn months() -> Vec<String> {
    ["2025-12", "2026-01", "2026-02", "2026-03"].iter().map(|s| s.to_string()).collect()
}

#[test]
fn each_account_and_the_totals_at_the_end_of_each_month_from_your_side() {
    let (_d, s) = store();
    let h = s.balance_history(&months()).unwrap();
    assert_eq!(h.months, months());
    let of = |a: &str| h.accounts.iter().find(|x| x.account == a).unwrap_or_else(|| panic!("{a}: {h:?}"));
    assert_eq!(of("assets:checking").values, vec![dec!(0), dec!(1000.00), dec!(1000.00), dec!(630.00)]);
    // The value mark shows in the month it was booked.
    assert_eq!(of("assets:vehicle:civic").values, vec![dec!(0), dec!(4000.00), dec!(3300.00), dec!(3300.00)]);
    assert!(!of("assets:vehicle:civic").on_budget);
    // The kind As paid uses: property here, none for a debt.
    assert_eq!(of("assets:vehicle:civic").kind, Some(glean_core::models::account::AssetKind::Property));
    assert_eq!(of("liabilities:credit:visa").kind, None);
    // What you owe is positive; a card paid past zero is in credit, negative.
    let visa = of("liabilities:credit:visa");
    assert_eq!((visa.label, visa.values.clone()), ("owe", vec![dec!(0), dec!(0), dec!(300.00), dec!(-20.00)]));
    // Not counted in net worth, not on the chart.
    assert!(h.accounts.iter().all(|a| a.account != "assets:shoebox"));
    assert_eq!(h.assets, vec![dec!(0), dec!(5000.00), dec!(4300.00), dec!(3930.00)]);
    assert_eq!(h.debts, vec![dec!(0), dec!(0), dec!(300.00), dec!(-20.00)]);
    assert_eq!(h.net_worth, vec![dec!(0), dec!(5000.00), dec!(4000.00), dec!(3950.00)]);
}

#[test]
fn net_worth_agrees_with_the_trend_and_the_basis_does_not_apply() {
    let (_d, s) = store();
    let h = s.balance_history(&months()).unwrap();
    let trend = s.net_worth_trend(&months()).unwrap();
    assert_eq!(h.net_worth, trend.iter().map(|r| r.net_worth).collect::<Vec<_>>());
    // Spread out would depreciate the car; the balance sheet shows the marks.
    for b in [Basis::Paid, Basis::Spread] {
        let n = s.five_numbers_scoped(2026, 3, &Scope::default().with_basis(b)).unwrap();
        assert_eq!(n.net_worth, *h.net_worth.last().unwrap());
    }
    assert!(s.balance_history(&["2026-13".to_string()]).is_err());
}
