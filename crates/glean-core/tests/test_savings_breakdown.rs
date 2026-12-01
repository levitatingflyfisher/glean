//! Where pay went, through the store: gross pay into taxes, spending and
//! the pieces of what was saved, from a real journal on disk. The identity
//! `earned − taxes − spent − big purchases = Σ pieces + timing + not placed`
//! must hold under both bases, and an opening balance must never count as
//! saving.

use chrono::NaiveDate;
use glean_core::analytics::savings::{Piece, SavingsBreakdown};
use glean_core::scope::{Basis, Scope};
use glean_core::store::GleanStore;
use rust_decimal::Decimal;
use rust_decimal_macros::dec;
use std::fs;
use tempfile::{tempdir, TempDir};

const JOURNAL: &str = "\
2026-01-01 * Opening balance
    assets:savings:emergency            $10000.00
    equity:opening-balances

2026-03-13 * Acme Payroll
    income:salary                      -$5000.00
    assets:retirement:401k:roth          $800.00
    assets:hsa                           $300.00
    expenses:taxes:payroll:federal       $700.00
    expenses:insurance:life               $25.00
    assets:checking                     $3175.00

2026-03-15 * Grocer
    expenses:food:groceries              $400.00
    liabilities:credit:visa             -$400.00

2026-03-16 * Home insurance, a year
    expenses:insurance:home             $1200.00  ; spread: 12m
    assets:checking                    -$1200.00

2026-03-20 * Car loan
    liabilities:loan:car                 $450.00
    expenses:interest                     $50.00
    assets:checking                     -$500.00

2026-03-25 * Card payment
    liabilities:credit:visa              $300.00
    assets:checking                     -$300.00

2026-03-28 * Buy index fund
    assets:investments:brokerage         $500.00
    assets:checking                     -$500.00
";

const ACCOUNTS: &str = "account assets:checking
account assets:savings:emergency
account liabilities:credit:visa
account assets:retirement:401k:roth
    ; glean-is-budgeted: false
account assets:hsa
    ; glean-is-budgeted: false
account assets:investments:brokerage
    ; glean-is-budgeted: false
account liabilities:loan:car
    ; glean-is-budgeted: false
";

fn store() -> (TempDir, GleanStore) {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), "[sync]\njournal_dir = \".\"\ncache_path = \":memory:\"\n").unwrap();
    fs::write(dir.path().join("accounts.journal"), ACCOUNTS).unwrap();
    fs::write(dir.path().join("2026.journal"), JOURNAL).unwrap();
    let s = GleanStore::from_dir(dir.path()).unwrap();
    (dir, s)
}

fn d(s: &str) -> NaiveDate {
    NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
}

fn year(basis: Basis) -> Scope {
    Scope { from: Some(d("2026-01-01")), to: Some(d("2026-12-31")), basis, ..Scope::default() }
}

fn piece(b: &SavingsBreakdown, p: Piece) -> Decimal {
    b.pieces.iter().find(|x| x.piece == p).unwrap().amount
}

fn identity(b: &SavingsBreakdown) {
    let sum: Decimal = b.pieces.iter().map(|p| p.amount).sum();
    assert_eq!(b.earned - b.taxes - b.spent - b.big_purchases, sum + b.timing + b.not_placed, "{b:#?}");
}

#[test]
fn as_paid_splits_gross_pay_to_the_cent() {
    let (_d, s) = store();
    let b = s.savings_breakdown(&year(Basis::Paid)).unwrap();
    identity(&b);
    assert_eq!(b.earned, dec!(5000.00));
    assert_eq!(b.taxes, dec!(700.00));
    // Insurance withheld from pay, groceries, the yearly bill, loan interest.
    assert_eq!(b.spent, dec!(1675.00));
    assert_eq!(piece(&b, Piece::Retirement), dec!(800.00));
    assert_eq!(piece(&b, Piece::Hsa), dec!(300.00));
    assert_eq!(piece(&b, Piece::Brokerage), dec!(500.00));
    assert_eq!(piece(&b, Piece::Debt), dec!(450.00));
    // Checking 3175 − 1200 − 500 − 300 − 500 = 675, less 100 still on the card.
    // The opening balance on the savings account is not saving.
    assert_eq!(piece(&b, Piece::Cash), dec!(575.00));
    assert_eq!((b.timing, b.not_placed), (dec!(0), dec!(0)));
    assert_eq!(b.saved, dec!(2625.00));
    assert_eq!(b.savings_rate, Some(dec!(0.6105)), "2625 of 4300 after-tax pay");
}

#[test]
fn spread_out_counts_one_slice_and_shows_the_rest_as_timing() {
    let (_d, s) = store();
    let b = s.savings_breakdown(&Scope { to: Some(d("2026-03-31")), ..year(Basis::Spread) }).unwrap();
    identity(&b);
    // 100 of the 1200 bill in March.
    assert_eq!(b.spent, dec!(575.00));
    assert_eq!(b.timing, dec!(1100.00));
    assert_eq!(b.big_purchases, dec!(0));
    assert_eq!(piece(&b, Piece::Cash), dec!(575.00), "the pieces are facts under both bases");
}

#[test]
fn a_month_reads_alone_and_a_filter_gives_no_rate() {
    let (_d, s) = store();
    let jan = s.savings_breakdown(&Scope { to: Some(d("2026-01-31")), ..year(Basis::Paid) }).unwrap();
    identity(&jan);
    assert_eq!((jan.earned, jan.saved, jan.not_placed), (dec!(0), dec!(0), dec!(0)));
    let tagged = Scope { categories: vec!["expenses:food".into()], ..year(Basis::Paid) };
    let b = s.savings_breakdown(&tagged).unwrap();
    identity(&b);
    assert_eq!(b.spent, dec!(400.00));
    assert_eq!(b.savings_rate, None);
}

#[test]
fn three_buckets_share_out_after_tax_pay_and_payroll_saving_is_savings() {
    let (_d, s) = store();
    let months = vec!["2026-03".to_string()];
    let split = s.bucket_split(&months, &Scope::default()).unwrap();
    let m = &split.months[0];
    assert_eq!((m.earned, m.taxes, m.after_tax), (dec!(5000.00), dec!(700.00), dec!(4300.00)));
    assert_eq!(m.needs + m.wants + m.giving, dec!(1675.00), "taxes are never a need or a want");
    // The 401k, HSA, brokerage, cash and loan principal: all kept.
    assert_eq!(m.savings, dec!(2625.00));
    let b = s.savings_breakdown(&Scope { from: Some(d("2026-03-01")), to: Some(d("2026-03-31")), ..Scope::default() }).unwrap();
    assert_eq!(m.savings, b.saved - b.drawn, "the buckets and the flow picture agree");
    assert!(split.categories.iter().all(|c| !c.account.starts_with("expenses:taxes")));
}

#[test]
fn a_history_year_has_buckets_and_saving() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), "[sync]\njournal_dir = \".\"\ncache_path = \":memory:\"\n").unwrap();
    fs::write(dir.path().join("accounts.journal"), "account equity:history\n").unwrap();
    fs::write(dir.path().join("2024.journal"), "\
2024-03-01 * Salary (from the old sheet)
    income:salary            -$4000.00
    equity:history            $4000.00

2024-03-05 * Groceries (from the old sheet)
    expenses:food:groceries   $412.38  ; made-up amount
    equity:history           -$412.38  ; made-up amount
").unwrap();
    let s = GleanStore::from_dir(dir.path()).unwrap();
    let b = s.savings_breakdown(&Scope { from: Some(d("2024-01-01")), to: Some(d("2024-12-31")), ..Scope::default() }).unwrap();
    identity(&b);
    assert_eq!((b.earned, b.spent), (dec!(4000.00), dec!(412.38))); // made-up amount
    assert_eq!(piece(&b, Piece::Cash), dec!(3587.62)); // made-up amount
    assert_eq!(b.excluded_transactions, 0);
    let split = s.bucket_split(&["2024-03".to_string()], &Scope::default()).unwrap();
    let m = &split.months[0];
    assert_eq!((m.after_tax, m.needs + m.wants, m.savings), (dec!(4000.00), dec!(412.38), dec!(3587.62))); // made-up amount
}
