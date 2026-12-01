//! The reporting basis — As paid and Spread out — end to end.
//!
//! One synthetic household year: pay every month, groceries on the card, a
//! six-month car insurance bill tagged `spread: 6m`, a yearly membership on
//! the card tagged `spread:12m`, and a used car bought from checking into an
//! off-budget tracking account, tagged `life: 8y`, marked down once and sold
//! at a loss — with the loss booked in the journal, as households do.
//!
//! The invariants (docs/research/2026-10-accounting-modes-and-views.md,
//! "The correctness rules glean must hold"):
//! - over the car's life, Spread total = As-paid total = journal total;
//! - net worth is identical under both bases;
//! - the booked loss is never counted twice;
//! - every surface agrees on a month's spending, under each basis;
//! - nothing is written to the journal.

use glean_core::scope::{Basis, Scope};
use glean_core::store::GleanStore;
use rust_decimal::Decimal;
use rust_decimal_macros::dec;
use tempfile::TempDir;

const ACCOUNTS: &str = "\
account assets:checking
account liabilities:credit:visa
account assets:vehicle:civic
    ; glean-is-budgeted: false
";

fn journal() -> String {
    let mut j = String::new();
    let mut n = 0u32;
    let mut tx = |date: &str, payee: &str, legs: &[(&str, &str, &str)]| {
        n += 1;
        j.push_str(&format!("{date} * {payee}\n    ; glean-id: 00000000-0000-4000-a000-{n:012}\n"));
        for (acct, amt, tag) in legs {
            if tag.is_empty() {
                j.push_str(&format!("    {acct:<40}  {amt}\n"));
            } else {
                j.push_str(&format!("    {acct:<40}  {amt}  ; {tag}\n"));
            }
        }
        j.push('\n');
    };
    for m in 1..=12 {
        tx(&format!("2026-{m:02}-05"), "Payroll", &[("assets:checking", "$5000.00", ""), ("income:salary", "-$5000.00", "")]);
        tx(&format!("2026-{m:02}-10"), "Market", &[("expenses:food:groceries", "$400.00", ""), ("liabilities:credit:visa", "-$400.00", "")]);
        tx(&format!("2026-{m:02}-25"), "Visa autopay", &[("liabilities:credit:visa", "$400.00", ""), ("assets:checking", "-$400.00", "")]);
    }
    tx("2026-01-12", "Lantern Mutual, auto 6 months", &[
        ("expenses:insurance:auto", "$1080.00", "spread: 6m"),
        ("assets:checking", "-$1080.00", "spread: 6m"),
    ]);
    tx("2026-03-09", "Warehouse club membership", &[
        ("expenses:subscriptions", "$130.00", "spread:12m"),
        ("liabilities:credit:visa", "-$130.00", ""),
    ]);
    tx("2026-03-14", "Valley Auto, used car", &[
        ("assets:vehicle:civic", "$14000.00", "life: 8y"),
        ("assets:checking", "-$14000.00", ""),
    ]);
    tx("2026-06-30", "Value mark", &[
        ("expenses:auto:depreciation", "$700.00", ""),
        ("assets:vehicle:civic", "-$700.00", ""),
    ]);
    tx("2026-11-20", "Sold the car", &[
        ("assets:checking", "$6300.00", ""),
        ("expenses:auto:depreciation", "$7000.00", ""),
        ("assets:vehicle:civic", "-$13300.00", ""),
    ]);
    j
}

fn store() -> (TempDir, GleanStore) {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("glean.toml"), "[sync]\njournal_dir = \".\"\n").unwrap();
    std::fs::write(dir.path().join("accounts.journal"), ACCOUNTS).unwrap();
    std::fs::write(dir.path().join("2026.journal"), journal()).unwrap();
    let store = GleanStore::from_dir(dir.path()).unwrap();
    (dir, store)
}

fn d(s: &str) -> chrono::NaiveDate {
    s.parse().unwrap()
}

fn over(basis: Basis, from: &str, to: &str) -> Scope {
    Scope { from: Some(d(from)), to: Some(d(to)), basis, ..Scope::default() }
}

fn spent_on(store: &GleanStore, basis: Basis, from: &str, to: &str, account: &str) -> Decimal {
    store
        .scope_totals(&over(basis, from, to))
        .unwrap()
        .expense_categories
        .into_iter()
        .filter(|(a, _)| a == account)
        .map(|(_, v)| v)
        .sum()
}

#[test]
fn over_the_cars_life_spread_equals_as_paid_equals_the_journal() {
    let (_dir, store) = store();
    // Through the end of the car's would-be life, so every slice is in view.
    let (from, to) = ("2026-01-01", "2034-12-31");
    // Under Spread the booked loss is suppressed …
    assert_eq!(
        spent_on(&store, Basis::Spread, from, to, "expenses:auto:depreciation"),
        dec!(0),
        "the booked write-downs are suppressed under Spread out"
    );
    // … and replaced by the slices plus the settlement at sale.
    let spread = spent_on(&store, Basis::Spread, from, to, "expenses:depreciation");
    let paid = store.scope_totals(&over(Basis::Paid, from, to)).unwrap();
    assert_eq!(paid.big_purchases, dec!(7700.00), "14,000 out, 6,300 back");
    assert_eq!(spent_on(&store, Basis::Paid, from, to, "expenses:auto:depreciation"), dec!(0), "As paid never sees the booked loss");
    assert_eq!(spread, dec!(7700.00));
    // The journal's own figure: 700 marked down + 7,000 booked at sale.
    let raw: Decimal = store
        .transactions_in_scope(&Scope::default())
        .unwrap()
        .iter()
        .flat_map(|t| t.postings.iter())
        .filter(|p| p.account == "expenses:auto:depreciation")
        .map(|p| p.amount)
        .sum();
    assert_eq!(raw, dec!(7700.00));
}

#[test]
fn the_car_is_depreciated_monthly_until_it_is_sold_then_settled_once() {
    let (_dir, store) = store();
    let months: Vec<String> = (1..=12).map(|m| format!("2026-{m:02}")).collect();
    let spread = Scope::default().with_basis(Basis::Spread);
    let rows = store.spending_by_category_scoped(&months, 2, &spread).unwrap();
    let dep = |m: &str| -> Decimal {
        rows.iter().filter(|r| r.month == m && r.category == "expenses:depreciation").map(|r| r.amount).sum()
    };
    assert_eq!(dep("2026-02"), dec!(0), "nothing before the purchase");
    assert_eq!(dep("2026-03"), dec!(145.83), "14,000 over 96 months"); // made-up amount
    assert_eq!(dep("2026-10"), dec!(145.83)); // made-up amount
    // Sold in November: no slice that month, one settling line of what the
    // journal booked (7,700) less the eight slices already counted.
    assert_eq!(dep("2026-11"), dec!(7700.00) - dec!(145.83) * dec!(8)); // made-up amount
    assert_eq!(dep("2026-12"), dec!(0), "nothing after the sale");
    assert!(
        rows.iter().all(|r| r.category != "expenses:auto"),
        "the journal's own write-downs are not counted alongside the slices"
    );
}

#[test]
fn a_prepaid_bill_lands_in_every_month_it_covers_even_when_the_view_starts_later() {
    let (_dir, store) = store();
    let may = |b| spent_on(&store, b, "2026-05-01", "2026-05-31", "expenses:insurance:auto");
    assert_eq!(may(Basis::Spread), dec!(180.00), "a sixth of the January bill");
    assert_eq!(may(Basis::Paid), dec!(0), "nothing was paid in May");
    let jan = |b| spent_on(&store, b, "2026-01-01", "2026-01-31", "expenses:insurance:auto");
    assert_eq!(jan(Basis::Paid), dec!(1080.00));
    assert_eq!(jan(Basis::Spread), dec!(180.00));
    assert_eq!(spent_on(&store, Basis::Spread, "2026-07-01", "2026-07-31", "expenses:insurance:auto"), dec!(0));
    // A yearly membership charged on the card in March, `spread:12m`.
    let mar = spent_on(&store, Basis::Spread, "2026-03-01", "2026-03-31", "expenses:subscriptions");
    assert_eq!(mar, dec!(10.83)); // made-up amount
    let year = spent_on(&store, Basis::Spread, "2026-03-01", "2027-02-28", "expenses:subscriptions");
    assert_eq!(year, dec!(130.00), "the slices add back up to the bill, to the cent");
}

#[test]
fn net_worth_is_identical_under_both_bases() {
    let (_dir, store) = store();
    for m in 1..=12 {
        let p = store.five_numbers_scoped(2026, m, &Scope::default().with_basis(Basis::Paid)).unwrap();
        let s = store.five_numbers_scoped(2026, m, &Scope::default().with_basis(Basis::Spread)).unwrap();
        assert_eq!(p.net_worth, s.net_worth, "month {m}");
    }
}

#[test]
fn as_paid_kept_is_the_change_in_net_worth_and_spread_says_it_is_not() {
    let (_dir, store) = store();
    let nw = |y: i32, m: u32| store.five_numbers(y, m).unwrap().net_worth;
    // January: no tracking-asset revaluation, so the change in net worth is
    // exactly the cash kept.
    let paid = store.five_numbers_scoped(2026, 1, &Scope::default().with_basis(Basis::Paid)).unwrap();
    let spread = store.five_numbers_scoped(2026, 1, &Scope::default().with_basis(Basis::Spread)).unwrap();
    let change = nw(2026, 1) - nw(2025, 12);
    assert_eq!(paid.net_cash_flow, change);
    assert_ne!(spread.net_cash_flow, change, "Spread out counts 180 of the 1,080 bill");
    assert_eq!(spread.net_cash_flow - change, dec!(900.00));
    assert!(Basis::Spread.cash_flow_note().is_some_and(|n| n.contains("net worth")));
    assert!(Basis::Paid.cash_flow_note().is_none());
}

#[test]
fn every_surface_agrees_on_a_months_spending_under_each_basis() {
    let (_dir, store) = store();
    for basis in [Basis::Paid, Basis::Spread] {
        let all = Scope::default().with_basis(basis);
        let march = over(basis, "2026-03-01", "2026-03-31");
        let five = store.five_numbers_scoped(2026, 3, &all).unwrap().total_expenses;
        let ie = store.income_vs_expense_scoped(&["2026-03".to_string()], &all).unwrap()[0].expense;
        let cats: Decimal = store.category_spending_scoped(2026, Some(3), &all).unwrap().iter().map(|(_, v)| *v).sum();
        let tree: Decimal = store
            .spending_by_category_scoped(&["2026-03".to_string()], 3, &all)
            .unwrap()
            .iter()
            .map(|r| r.amount)
            .sum();
        let pace = store.spending_pace("2026-03", 1, &all, d("2026-04-15")).unwrap();
        let totals = store.scope_totals(&march).unwrap().expenses;
        let over_ = store.five_numbers_over(&march).unwrap().total_expenses;
        for (name, v) in [("income vs expense", ie), ("categories", cats), ("category tree", tree),
                          ("pace", *pace.current.last().unwrap()), ("scope totals", totals), ("five over", over_)] {
            assert_eq!(v, five, "{basis:?}: {name} disagrees with Five Numbers");
        }
        let big = store.income_vs_expense_scoped(&["2026-03".to_string()], &all).unwrap()[0].big_purchases;
        assert_eq!(big, store.five_numbers_scoped(2026, 3, &all).unwrap().big_purchases);
    }
}

#[test]
fn spread_slices_land_on_the_first_of_their_month_in_the_pace() {
    let (_dir, store) = store();
    let pace = store
        .spending_pace("2026-05", 1, &Scope::default().with_basis(Basis::Spread), d("2026-05-31"))
        .unwrap();
    // Insurance 180 + membership 10.83 + car 145.83, all on May 1. // made-up amount
    assert_eq!(pace.current[0], dec!(336.66)); // made-up amount
}

#[test]
fn nothing_is_written_to_the_journal() {
    let (dir, store) = store();
    let before = std::fs::read_to_string(dir.path().join("2026.journal")).unwrap();
    let _ = store.scope_totals(&Scope::default().with_basis(Basis::Spread)).unwrap();
    let _ = store.spread_items(&Scope::default()).unwrap();
    assert_eq!(std::fs::read_to_string(dir.path().join("2026.journal")).unwrap(), before);
}

#[test]
fn spread_items_say_what_is_spread() {
    let (_dir, store) = store();
    let items = store.spread_items(&Scope::default()).unwrap();
    let car = items.iter().find(|i| i.kind == "depreciation").unwrap();
    assert_eq!((car.total, car.months, car.monthly), (dec!(14000.00), 96, dec!(145.83))); // made-up amount
    assert_eq!(car.disposed, Some(d("2026-11-20")));
    let ins = items.iter().find(|i| i.payee.starts_with("Lantern")).unwrap();
    assert_eq!((ins.kind, ins.total, ins.months, ins.monthly), ("prepaid", dec!(1080.00), 6, dec!(180.00)));
}

#[test]
fn a_resale_value_stops_depreciation_there() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("glean.toml"), "[spread]\ndepreciation_account = \"expenses:auto:wear\"\n").unwrap();
    std::fs::write(dir.path().join("accounts.journal"), ACCOUNTS).unwrap();
    std::fs::write(
        dir.path().join("2026.journal"),
        "2026-03-14 * Valley Auto\n    ; glean-id: 10000000-0000-4000-8000-000000000001\n    assets:vehicle:civic  $14000.00  ; life: 8y, resale: 2000\n    assets:checking  -$14000.00\n",
    )
    .unwrap();
    let store = GleanStore::from_dir(dir.path()).unwrap();
    let all = over(Basis::Spread, "2026-01-01", "2040-12-31");
    let t = store.scope_totals(&all).unwrap();
    assert_eq!(t.expense_categories, vec![("expenses:auto:wear".to_string(), dec!(12000.00))]);
    let n = store.five_numbers_scoped(2026, 4, &Scope::default().with_basis(Basis::Spread)).unwrap();
    assert_eq!(n.total_expenses, dec!(125.00), "12,000 over 96 months");
}

#[test]
fn a_bad_spread_default_is_refused_at_load() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("glean.toml"), "[spread]\ndefault_life = \"a while\"\n").unwrap();
    let err = GleanStore::from_dir(dir.path()).err().expect("refused");
    assert!(err.to_string().contains("default_life"), "{err}");
}

#[test]
fn a_hand_written_tag_with_a_space_does_not_break_the_tag_list() {
    let (_dir, store) = store();
    // `life: 8y` and `spread: 6m` are in the journal; neither is a filter tag.
    let tags = store.tag_summaries(&Scope::default()).unwrap();
    assert!(tags.iter().all(|t| !t.tag.contains(' ')), "{tags:?}");
    assert!(tags.iter().any(|t| t.tag == "spread:12m"), "{tags:?}");
}

#[test]
fn envelopes_hold_money_you_have_so_a_value_mark_never_drains_one() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("glean.toml"),
        "[[envelope]]\nname = \"Car\"\naccounts = [\"expenses:auto\"]\ndefault_monthly = \"100.00\"\n",
    )
    .unwrap();
    std::fs::write(dir.path().join("accounts.journal"), ACCOUNTS).unwrap();
    std::fs::write(dir.path().join("2026.journal"), journal()).unwrap();
    let store = GleanStore::from_dir(dir.path()).unwrap();
    // June: a 700 value mark-down booked to expenses:auto:depreciation.
    let june = store.get_envelope_status(2026, 6).unwrap();
    assert_eq!(june[0].spent, dec!(0), "no money moved");
    // November: the sale books 7,000 of loss; the cash came in, none went out.
    let nov = store.get_envelope_status(2026, 11).unwrap();
    assert_eq!(nov[0].spent, dec!(0));
    // To Be Budgeted is funded with the pay that arrived.
    let tbb = store.get_to_be_budgeted("2026-01").unwrap();
    assert_eq!(tbb.income, dec!(5000.00));
}

// ─── spread-end: a spread purchase that ended early ───────────────────────

/// A laptop bought on the card in January 2025, `spread: 12m`, with `tags`
/// on its expense posting.
fn laptop(tags: &str) -> (TempDir, GleanStore) {
    laptop_legs(&format!("    expenses:electronics  $1200.00  ; {tags}\n    liabilities:credit:visa  -$1200.00\n"))
}

fn laptop_legs(legs: &str) -> (TempDir, GleanStore) {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("glean.toml"), "[sync]\njournal_dir = \".\"\n").unwrap();
    std::fs::write(dir.path().join("accounts.journal"), ACCOUNTS).unwrap();
    std::fs::write(
        dir.path().join("2025.journal"),
        format!("2025-01-15 * Laptop\n    ; glean-id: 00000000-0000-4000-b000-000000000001\n{legs}"),
    )
    .unwrap();
    let store = GleanStore::from_dir(dir.path()).unwrap();
    (dir, store)
}

/// Spread-out spending on `account` in each month of 2025 and 2026.
fn by_month(store: &GleanStore, account: &str) -> Vec<Decimal> {
    (0..24)
        .map(|k| {
            let (y, m) = (2025 + k / 12, k % 12 + 1);
            let last = chrono::NaiveDate::from_ymd_opt(y + m / 12, (m % 12 + 1) as u32, 1).unwrap().pred_opt().unwrap();
            spent_on(store, Basis::Spread, &format!("{y}-{m:02}-01"), &last.to_string(), account)
        })
        .collect()
}

#[test]
fn a_spread_that_ended_early_counts_its_slices_then_settles_the_rest_in_the_end_month() {
    let (_dir, store) = laptop("spread: 12m, spread-end: 2025-04");
    let months = by_month(&store, "expenses:electronics");
    assert_eq!(&months[..5], &[dec!(100), dec!(100), dec!(100), dec!(900), dec!(0)], "stolen in April");
    assert!(months[4..].iter().all(|d| d.is_zero()), "nothing after the end month: {months:?}");
    // Over all time the two bases agree, to the cent.
    let (from, to) = ("2020-01-01", "2035-12-31");
    let spread = store.scope_totals(&over(Basis::Spread, from, to)).unwrap().expenses;
    let paid = store.scope_totals(&over(Basis::Paid, from, to)).unwrap().expenses;
    assert_eq!((spread, paid), (dec!(1200.00), dec!(1200.00)));
    // The settle line is named the way a sold asset's is: by `disposed`.
    let items = store.spread_items(&Scope::default()).unwrap();
    assert_eq!(items.len(), 1);
    let i = &items[0];
    assert_eq!((i.kind, i.total, i.months, i.monthly), ("prepaid", dec!(1200.00), 12, dec!(100.00)));
    assert_eq!(i.disposed, Some(d("2025-04-01")));
    assert!(store.load_warnings().unwrap().is_empty());
}

#[test]
fn a_spread_end_on_or_after_the_natural_finish_changes_nothing() {
    let (_p, plain) = laptop("spread: 12m");
    let want = by_month(&plain, "expenses:electronics");
    assert_eq!(want[0], dec!(100));
    for tags in ["spread: 12m, spread-end: 2025-12", "spread: 12m, spread-end:2027-01"] {
        let (_d, s) = laptop(tags);
        assert_eq!(by_month(&s, "expenses:electronics"), want, "{tags}");
        assert_eq!(s.spread_items(&Scope::default()).unwrap()[0].disposed, None, "{tags}");
        assert!(s.load_warnings().unwrap().is_empty(), "{tags}");
    }
}

#[test]
fn a_spread_end_glean_cannot_use_is_ignored_with_a_warning() {
    let (_p, plain) = laptop("spread: 12m");
    let want = by_month(&plain, "expenses:electronics");
    for (tags, says) in [
        ("spread: 12m, spread-end: 2024-11", "before"),
        ("spread: 12m, spread-end: April", "YYYY-MM"),
    ] {
        let (_d, s) = laptop(tags);
        assert_eq!(by_month(&s, "expenses:electronics"), want, "{tags}: the spread runs its full length");
        assert_eq!(s.spread_items(&Scope::default()).unwrap()[0].disposed, None, "{tags}");
        let w = s.load_warnings().unwrap();
        assert_eq!(w.len(), 1, "{tags}: {w:?}");
        assert_eq!(w[0].payee, "Laptop");
        assert!(w[0].message.contains("spread-end") && w[0].message.contains(says), "{tags}: {}", w[0].message);
    }
    // With no `spread` tag there is nothing to end: counted at once, as untagged.
    let (_d, s) = laptop("spread-end: 2025-04");
    let months = by_month(&s, "expenses:electronics");
    assert_eq!(months[0], dec!(1200));
    assert!(s.spread_items(&Scope::default()).unwrap().is_empty());
    let w = s.load_warnings().unwrap();
    assert_eq!(w.len(), 1, "{w:?}");
    assert!(w[0].message.contains("no `spread`"), "{}", w[0].message);
}

#[test]
fn a_refund_leg_in_an_ended_spread_settles_too() {
    // A 120 gift card back inside the purchase, spread with it.
    let (_d, s) = laptop_legs(
        "    expenses:electronics  $1200.00  ; spread: 12m, spread-end: 2025-04\n    expenses:gifts  -$120.00\n    liabilities:credit:visa  -$1080.00\n",
    );
    let e = by_month(&s, "expenses:electronics");
    assert_eq!(&e[..5], &[dec!(100), dec!(100), dec!(100), dec!(900), dec!(0)]);
    let (from, to) = ("2020-01-01", "2035-12-31");
    let gifts = spent_on(&s, Basis::Spread, from, to, "expenses:gifts");
    assert_eq!(gifts, dec!(-120.00));
    assert_eq!(spent_on(&s, Basis::Spread, "2025-04-01", "2025-04-30", "expenses:gifts"), dec!(-90.00));
    let spread = s.scope_totals(&over(Basis::Spread, from, to)).unwrap().expenses;
    let paid = s.scope_totals(&over(Basis::Paid, from, to)).unwrap().expenses;
    assert_eq!((spread, paid), (dec!(1080.00), dec!(1080.00)));
}
