//! Investing is saving (owner ruling, 2026-10): under As paid, money moved
//! from an on-budget account into an off-budget investment is kept money —
//! it raises the savings rate and lands in Three buckets → Savings — while
//! money moved into property (a car) stays a big purchase.

use glean_core::analytics::five_numbers::SavingsRate;
use glean_core::scope::{Basis, Scope};
use glean_core::store::GleanStore;
use rust_decimal_macros::dec;
use tempfile::TempDir;

const ACCOUNTS: &str = "\
account assets:checking
account assets:investments:brokerage
    ; glean-is-budgeted: false
account assets:vehicle
    ; glean-is-budgeted: false
account assets:savings:boat
    ; glean-is-budgeted: false
    ; glean-kind: property
";

fn tx(n: u32, date: &str, payee: &str, legs: &[(&str, &str)]) -> String {
    let mut s = format!("{date} * {payee}\n    ; glean-id: 00000000-0000-4000-a000-{n:012}\n");
    for (a, amt) in legs {
        s.push_str(&format!("    {a:<40}  {amt}\n"));
    }
    s.push('\n');
    s
}

fn base() -> String {
    tx(1, "2026-03-01", "Payroll", &[("assets:checking", "$5000.00"), ("income:salary", "-$5000.00")])
        + &tx(2, "2026-03-05", "Rent", &[("expenses:housing:rent", "$2000.00"), ("assets:checking", "-$2000.00")])
}

fn store(extra: &str) -> (TempDir, GleanStore) {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("glean.toml"), "[sync]\njournal_dir = \".\"\n").unwrap();
    std::fs::write(dir.path().join("accounts.journal"), ACCOUNTS).unwrap();
    std::fs::write(dir.path().join("2026.journal"), base() + extra).unwrap();
    let s = GleanStore::from_dir(dir.path()).unwrap();
    (dir, s)
}

fn march() -> Vec<String> {
    vec!["2026-03".to_string()]
}

fn rate(r: &SavingsRate) -> rust_decimal::Decimal {
    match r {
        SavingsRate::Rate { rate } => *rate,
        other => panic!("{other:?}"),
    }
}

#[test]
fn checking_to_a_brokerage_raises_the_savings_rate_and_adds_no_big_purchase() {
    let (_d, s) = store(&tx(3, "2026-03-10", "To brokerage", &[("assets:investments:brokerage", "$1500.00"), ("assets:checking", "-$1500.00")]));
    let n = s.five_numbers(2026, 3).unwrap();
    assert_eq!(n.big_purchases, dec!(0));
    assert_eq!(n.net_cash_flow, dec!(3000.00));
    assert_eq!(n.savings_rate, dec!(0.6));
    let r = s.savings_rates(&march(), &Scope::default()).unwrap();
    assert_eq!(rate(&r.on_take_home), dec!(0.6));
    assert_eq!(rate(&r.on_gross), dec!(0.6));
    let b = s.bucket_split(&march(), &Scope::default()).unwrap();
    assert_eq!((b.months[0].big_purchases, b.months[0].savings), (dec!(0), dec!(3000.00)));
    assert_eq!(s.scope_totals(&Scope::default().with_basis(Basis::Paid)).unwrap().big_purchases, dec!(0));
}

#[test]
fn checking_to_a_vehicle_is_still_a_big_purchase() {
    let (_d, s) = store(&tx(3, "2026-03-10", "Valley Auto", &[("assets:vehicle", "$1500.00"), ("assets:checking", "-$1500.00")]));
    let n = s.five_numbers(2026, 3).unwrap();
    assert_eq!(n.big_purchases, dec!(1500.00));
    assert_eq!(n.savings_rate, dec!(0.3));
    let b = s.bucket_split(&march(), &Scope::default()).unwrap();
    assert_eq!((b.months[0].big_purchases, b.months[0].savings), (dec!(1500.00), dec!(1500.00)));
}

#[test]
fn an_explicit_glean_kind_overrides_the_name() {
    // `savings` in the name would make it an investment; the key says property.
    let (_d, s) = store(&tx(3, "2026-03-10", "Boat", &[("assets:savings:boat", "$1500.00"), ("assets:checking", "-$1500.00")]));
    assert_eq!(s.five_numbers(2026, 3).unwrap().big_purchases, dec!(1500.00));
}

#[test]
fn a_withdrawal_lowers_saving_only_by_what_it_pays_for() {
    // Held in checking: nothing changes, and it is not money back.
    let (_d, s) = store(&tx(3, "2026-03-10", "From brokerage", &[("assets:checking", "$1000.00"), ("assets:investments:brokerage", "-$1000.00")]));
    let n = s.five_numbers(2026, 3).unwrap();
    assert_eq!((n.big_purchases, n.net_cash_flow), (dec!(0), dec!(3000.00)));
    // Spent: saving falls by the spending, once.
    let (_d, s) = store(
        &(tx(3, "2026-03-10", "From brokerage", &[("assets:checking", "$4000.00"), ("assets:investments:brokerage", "-$4000.00")])
            + &tx(4, "2026-03-12", "Roof", &[("expenses:housing:repair", "$4000.00"), ("assets:checking", "-$4000.00")])),
    );
    let n = s.five_numbers(2026, 3).unwrap();
    assert_eq!((n.big_purchases, n.net_cash_flow), (dec!(0), dec!(-1000.00)));
}

#[test]
fn net_worth_is_the_same_under_both_bases() {
    let (_d, s) = store(
        &(tx(3, "2026-03-10", "To brokerage", &[("assets:investments:brokerage", "$1500.00"), ("assets:checking", "-$1500.00")])
            + &tx(4, "2026-03-11", "Valley Auto", &[("assets:vehicle", "$900.00"), ("assets:checking", "-$900.00")])),
    );
    let paid = s.five_numbers_scoped(2026, 3, &Scope::default().with_basis(Basis::Paid)).unwrap();
    let spread = s.five_numbers_scoped(2026, 3, &Scope::default().with_basis(Basis::Spread)).unwrap();
    assert_eq!(paid.net_worth, spread.net_worth);
    assert_eq!(paid.net_worth, dec!(3000.00));
}

#[test]
fn an_investment_never_depreciates_under_spread_out() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("glean.toml"), "[sync]\njournal_dir = \".\"\n").unwrap();
    std::fs::write(dir.path().join("accounts.journal"), ACCOUNTS).unwrap();
    std::fs::write(
        dir.path().join("2026.journal"),
        base() + "2026-03-10 * To brokerage\n    ; glean-id: 10000000-0000-4000-8000-000000000003\n    assets:investments:brokerage  $1500.00  ; life: 5y\n    assets:checking  -$1500.00\n",
    )
    .unwrap();
    let s = GleanStore::from_dir(dir.path()).unwrap();
    let n = s.five_numbers_scoped(2026, 3, &Scope::default().with_basis(Basis::Spread)).unwrap();
    assert_eq!(n.total_expenses, dec!(2000.00), "no depreciation slice on an investment");
}

#[test]
fn the_balance_sheet_says_which_assets_are_investments_by_the_same_rule() {
    use glean_core::models::account::AssetKind;
    let (_d, s) = store(
        &(tx(3, "2026-03-10", "To brokerage", &[("assets:investments:brokerage", "$1500.00"), ("assets:checking", "-$1500.00")])
            + &tx(4, "2026-03-11", "Boat", &[("assets:savings:boat", "$900.00"), ("assets:checking", "-$900.00")])),
    );
    let bs = s.balance_sheet("2026-03-31".parse().unwrap()).unwrap();
    let kind = |a: &str| bs.iter().find(|r| r.account == a).unwrap().kind;
    assert_eq!(kind("assets:investments:brokerage"), Some(AssetKind::Investment));
    assert_eq!(kind("assets:savings:boat"), Some(AssetKind::Property), "glean-kind wins over the name");
}
