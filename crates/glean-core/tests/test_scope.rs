//! Scope — "any view over any subset of transactions".
//!
//! The fixture in `scope_fixture/` (kept outside `fixtures/`, which other
//! suites load whole) is small but carries every shape that
//! makes scoping subtle: a refund (credit to an expense account), a split
//! (one transaction, two expense legs), a transfer (liability ← asset), a
//! non-budgeted expense sink, income, a transaction tagged on its expense leg
//! only, one carrying two tags, and a trip that crosses a year boundary.
//!
//! The first test is the regression gate for the refactor that threads a
//! `Scope` through the aggregates: with no scope, every aggregate must return
//! exactly what it returned before scoping existed. The golden file was
//! captured from the pre-scope code (`GLEAN_BLESS=1` rewrites it; never bless
//! to make a refactor pass).

use glean_core::scope::{Basis, Scope};
use glean_core::store::GleanStore;
use std::path::{Path, PathBuf};
use tempfile::{tempdir, TempDir};

fn fixture_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/scope_fixture")
}

/// Copy the fixture into a fresh temp dir so write tests can't touch it.
fn fixture_store() -> (TempDir, GleanStore) {
    let dir = tempdir().unwrap();
    for f in ["glean.toml", "accounts.journal", "2025.journal", "2026.journal"] {
        std::fs::copy(fixture_dir().join(f), dir.path().join(f)).unwrap();
    }
    let store = GleanStore::from_dir(dir.path()).unwrap();
    (dir, store)
}

fn months() -> Vec<String> {
    ["2025-12", "2026-01", "2026-02"].iter().map(|s| s.to_string()).collect()
}

/// Every unscoped aggregate the Insights screen, the Dashboard and
/// `glean status` read, counted under `basis`, serialised in one
/// deterministic document. The `big_purchases` fields came with the basis
/// and are not in the pre-scope golden file; they are checked by name in the
/// basis tests, and left out here so the file still pins every number it
/// pinned before.
fn unscoped_snapshot(store: &GleanStore, basis: Basis) -> String {
    let all = Scope::default().with_basis(basis);
    let mut out = String::new();
    let mut push = |label: &str, mut v: serde_json::Value| {
        strip_big_purchases(&mut v);
        out.push_str(label);
        out.push('\n');
        out.push_str(&serde_json::to_string_pretty(&v).unwrap());
        out.push('\n');
    };
    for depth in 1..=3u8 {
        push(
            &format!("spending_by_category depth {depth}"),
            serde_json::to_value(store.spending_by_category_scoped(&months(), depth, &all).unwrap()).unwrap(),
        );
    }
    push("income_vs_expense", serde_json::to_value(store.income_vs_expense_scoped(&months(), &all).unwrap()).unwrap());
    push("net_worth_trend", serde_json::to_value(store.net_worth_trend(&months()).unwrap()).unwrap());
    for (y, m) in [(2025, 12), (2026, 1), (2026, 2)] {
        push(&format!("five_numbers {y}-{m}"), serde_json::to_value(store.five_numbers_scoped(y, m, &all).unwrap()).unwrap());
        push(
            &format!("category_spending {y}-{m}"),
            serde_json::to_value(store.category_spending_scoped(y, Some(m), &all).unwrap()).unwrap(),
        );
    }
    for y in [2025, 2026] {
        push(&format!("five_numbers_year {y}"), serde_json::to_value(store.five_numbers_year_scoped(y, &all).unwrap()).unwrap());
        push(
            &format!("category_spending_year {y}"),
            serde_json::to_value(store.category_spending_scoped(y, None, &all).unwrap()).unwrap(),
        );
    }
    out
}

fn strip_big_purchases(v: &mut serde_json::Value) {
    match v {
        serde_json::Value::Object(m) => {
            m.remove("big_purchases");
            m.values_mut().for_each(strip_big_purchases);
        }
        serde_json::Value::Array(a) => a.iter_mut().for_each(strip_big_purchases),
        _ => {}
    }
}

#[test]
fn unscoped_aggregates_match_the_pre_scope_golden_file() {
    // Today's numbers are Spread out with nothing tagged: the golden file,
    // captured before the basis existed, is what Spread out must still say.
    let (_tmp, mut store) = fixture_store();
    let got = unscoped_snapshot(&store, Basis::Spread);
    let golden = fixture_dir().join("golden_unscoped.txt");
    if std::env::var_os("GLEAN_BLESS").is_some() {
        std::fs::write(&golden, &got).unwrap();
    }
    let want = std::fs::read_to_string(&golden).expect("golden file missing — run once with GLEAN_BLESS=1 on the pre-scope code");
    assert_eq!(got, want, "an unscoped aggregate changed");

    // …and not because the untagged case skips the engine: read through
    // the basis engine, Spread out gives the same document.
    store.force_basis_engine();
    assert_eq!(unscoped_snapshot(&store, Basis::Spread), want, "the basis engine's Spread out differs from the income statement");
}

/// On this fixture nothing crosses the on-budget boundary except as income,
/// spending and transfers — no tracking assets — so As paid tells the same
/// story as the income statement.
#[test]
fn as_paid_matches_the_income_statement_on_a_ledger_with_no_tracking_assets() {
    let (_tmp, store) = fixture_store();
    let golden = std::fs::read_to_string(fixture_dir().join("golden_unscoped.txt")).unwrap();
    assert_eq!(unscoped_snapshot(&store, Basis::Paid), golden);
}

// ── Part A: batch tag edits ─────────────────────────────────────────────────

fn id(n: u32) -> uuid::Uuid {
    format!("00000000-0000-4000-a000-{n:012}").parse().unwrap()
}

fn journals(dir: &Path) -> (String, String) {
    (
        std::fs::read_to_string(dir.join("2025.journal")).unwrap(),
        std::fs::read_to_string(dir.join("2026.journal")).unwrap(),
    )
}

fn tagged_ids(store: &GleanStore, tag: &str) -> Vec<uuid::Uuid> {
    store.transactions_with_tag(tag).unwrap().into_iter().map(|t| t.id).collect()
}

#[test]
fn add_tags_many_reports_only_the_transactions_it_changed() {
    let (tmp, mut store) = fixture_store();
    let tags = vec!["trip:alps".to_string()];
    // 102 already carries the tag; 108 does not.
    let changes = store.add_tags_many(&[id(102), id(108)], &tags).unwrap();
    assert_eq!(changes.len(), 2);
    assert_eq!(changes[0].id, id(102));
    assert!(changes[0].tags.is_empty(), "already tagged → no change");
    assert_eq!(changes[1].id, id(108));
    assert_eq!(changes[1].tags, tags);

    let (_, y26) = journals(tmp.path());
    assert!(y26.contains("expenses:food:groceries                       $200.00  ; trip:alps\n"), "{y26}");
    assert!(y26.contains("liabilities:credit:amex                      -$200.00  ; trip:alps\n"), "{y26}");
    assert!(tagged_ids(&store, "trip:alps").contains(&id(108)), "cache sees it");
    // And a fresh load agrees with the cache.
    let reloaded = GleanStore::from_dir(tmp.path()).unwrap();
    assert!(tagged_ids(&reloaded, "trip:alps").contains(&id(108)));
}

#[test]
fn add_tags_many_names_a_leg_completion_as_partial() {
    // 106 (Train) carries trip:alps on its expense leg only. Adding it writes
    // the tag onto the other leg — a change, though not a new tag.
    let (tmp, mut store) = fixture_store();
    let tags = vec!["trip:alps".to_string(), "kid:emma".to_string()];
    let changes = store.add_tags_many(&[id(106)], &tags).unwrap();
    assert_eq!(changes[0].tags, vec!["kid:emma".to_string()], "only kid:emma is new to it");
    assert_eq!(changes[0].partial, vec!["trip:alps".to_string()], "trip:alps was on some legs");
    let (_, y26) = journals(tmp.path());
    assert!(y26.contains("assets:checking                               -$25.00  ; trip:alps, kid:emma\n"), "{y26}");

    // Every leg carries both now: a second run changes nothing and says so.
    let before = journals(tmp.path());
    let again = store.add_tags_many(&[id(106)], &tags).unwrap();
    assert!(again[0].tags.is_empty() && again[0].partial.is_empty(), "{again:?}");
    assert_eq!(journals(tmp.path()), before);
}

#[test]
fn remove_tags_names_a_tag_that_was_on_some_legs_only() {
    let (_tmp, mut store) = fixture_store();
    let changes = store.remove_tags(&[id(106), id(102)], &["trip:alps".to_string()]).unwrap();
    assert_eq!(changes[0].tags, vec!["trip:alps".to_string()]);
    assert_eq!(changes[0].partial, vec!["trip:alps".to_string()], "106 had it on one leg");
    assert!(changes[1].partial.is_empty(), "102 had it on every leg");
}

#[test]
fn add_tags_many_with_an_unknown_id_writes_nothing() {
    let (tmp, mut store) = fixture_store();
    let before = journals(tmp.path());
    let err = store.add_tags_many(&[id(108), id(999)], &["kid:emma".to_string()]);
    assert!(err.is_err());
    assert_eq!(journals(tmp.path()), before);
    assert!(!tagged_ids(&store, "kid:emma").contains(&id(108)));
}

#[test]
fn add_tags_many_with_a_bad_tag_writes_nothing() {
    let (tmp, mut store) = fixture_store();
    let before = journals(tmp.path());
    assert!(store.add_tags_many(&[id(108)], &["kid:emma".into(), "no-colon".into()]).is_err());
    assert_eq!(journals(tmp.path()), before);
}

#[test]
fn remove_tags_across_two_journal_files_updates_journal_and_cache() {
    let (tmp, mut store) = fixture_store();
    let tags = vec!["trip:alps".to_string()];
    let changes = store.remove_tags(&[id(102), id(105)], &tags).unwrap();
    assert!(changes.iter().all(|c| c.tags == tags), "{changes:?}");
    let (y25, y26) = journals(tmp.path());
    assert!(y25.contains("expenses:travel:air                           $600.00\n"), "{y25}");
    assert!(y26.contains("expenses:household                             $30.00\n"), "{y26}");
    let left = tagged_ids(&store, "trip:alps");
    assert!(!left.contains(&id(102)) && !left.contains(&id(105)));
    assert!(left.contains(&id(103)), "others keep it");
    // kid:emma rides on the same line as trip:alps on 103 and is untouched elsewhere.
    assert!(tagged_ids(&store, "kid:emma").contains(&id(103)));
}

#[test]
fn remove_tags_with_an_unknown_id_writes_nothing() {
    let (tmp, mut store) = fixture_store();
    let before = journals(tmp.path());
    assert!(store.remove_tags(&[id(102), id(999)], &["trip:alps".to_string()]).is_err());
    assert_eq!(journals(tmp.path()), before);
    assert!(tagged_ids(&store, "trip:alps").contains(&id(102)));
}

#[test]
fn remove_an_absent_tag_is_a_reported_no_op() {
    let (tmp, mut store) = fixture_store();
    let before = journals(tmp.path());
    let changes = store.remove_tags(&[id(108)], &["trip:alps".to_string()]).unwrap();
    assert!(changes[0].tags.is_empty());
    assert_eq!(journals(tmp.path()), before);
}

#[test]
fn remove_then_add_round_trips_the_journal_byte_for_byte() {
    let (tmp, mut store) = fixture_store();
    let before = journals(tmp.path());
    let tags = vec!["trip:alps".to_string()];
    store.remove_tags(&[id(102), id(105)], &tags).unwrap();
    store.add_tags_many(&[id(102), id(105)], &tags).unwrap();
    assert_eq!(journals(tmp.path()), before);
}

// ── Part B: scoped aggregates ──────────────────────────────────────────────

use rust_decimal::Decimal;
use rust_decimal_macros::dec;

fn date(s: &str) -> chrono::NaiveDate {
    chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
}

fn trip() -> Scope {
    Scope::tag("trip:alps")
}

fn year(y: i32) -> Scope {
    Scope { from: Some(date(&format!("{y}-01-01"))), to: Some(date(&format!("{y}-12-31"))), ..Scope::default() }
}

#[test]
fn scoped_five_numbers_over_a_cross_year_trip_match_hledger() {
    // hledger -f 2025.journal -f 2026.journal bal tag:trip=alps expenses → $1075.00
    let (_t, store) = fixture_store();
    let n = store.five_numbers_over(&trip()).unwrap();
    assert_eq!(n.total_expenses, dec!(1075.00), "refund nets, split counts both legs, leg-only tag counts");
    assert_eq!(n.total_income, dec!(40.00));
    assert_eq!(n.net_cash_flow, dec!(-1035.00));
}

#[test]
fn scoped_net_worth_is_the_whole_ledger_figure() {
    let (_t, store) = fixture_store();
    for (y, m) in [(2025, 12), (2026, 1)] {
        assert_eq!(
            store.five_numbers_scoped(y, m, &trip()).unwrap().net_worth,
            store.five_numbers(y, m).unwrap().net_worth,
        );
    }
    assert_eq!(
        store.five_numbers_year_scoped(2026, &trip()).unwrap().net_worth,
        store.five_numbers_year(2026).unwrap().net_worth,
    );
    let all_time = store.five_numbers_over(&Scope::default()).unwrap().net_worth;
    assert_eq!(store.five_numbers_over(&trip()).unwrap().net_worth, all_time);
}

#[test]
fn scoped_month_and_year_five_numbers() {
    let (_t, store) = fixture_store();
    let jan = store.five_numbers_scoped(2026, 1, &trip()).unwrap();
    assert_eq!((jan.total_income, jan.total_expenses), (dec!(40.00), dec!(125.00)));
    let y25 = store.five_numbers_year_scoped(2025, &trip()).unwrap();
    assert_eq!((y25.total_income, y25.total_expenses), (Decimal::ZERO, dec!(950.00)));
    assert!(!y25.total_income.is_sign_negative(), "never -0");
}

#[test]
fn scoped_spending_by_category_and_income_vs_expense() {
    let (_t, store) = fixture_store();
    let rows = store.spending_by_category_scoped(&months(), 2, &trip()).unwrap();
    let got: Vec<(String, String, Decimal)> =
        rows.into_iter().map(|r| (r.month, r.category, r.amount)).collect();
    assert_eq!(
        got,
        vec![
            ("2025-12".into(), "expenses:travel".into(), dec!(950.00)),
            ("2026-01".into(), "expenses:food".into(), dec!(70.00)),
            ("2026-01".into(), "expenses:household".into(), dec!(30.00)),
            ("2026-01".into(), "expenses:transportation".into(), dec!(25.00)),
        ]
    );
    let ie = store.income_vs_expense_scoped(&months(), &trip()).unwrap();
    let got: Vec<(Decimal, Decimal, Decimal)> = ie.iter().map(|r| (r.income, r.expense, r.net)).collect();
    assert_eq!(
        got,
        vec![
            (Decimal::ZERO, dec!(950.00), dec!(-950.00)),
            (dec!(40.00), dec!(125.00), dec!(-85.00)),
            (Decimal::ZERO, Decimal::ZERO, Decimal::ZERO),
        ]
    );
}

#[test]
fn scoped_category_spending_for_the_dashboard() {
    let (_t, store) = fixture_store();
    let jan = store.category_spending_scoped(2026, Some(1), &trip()).unwrap();
    assert_eq!(
        jan,
        vec![
            ("expenses:food".to_string(), dec!(70.00)),
            ("expenses:household".to_string(), dec!(30.00)),
            ("expenses:transportation".to_string(), dec!(25.00)),
        ]
    );
    let y25 = store.category_spending_scoped(2025, None, &trip()).unwrap();
    assert_eq!(y25, vec![("expenses:travel".to_string(), dec!(950.00))]);
}

#[test]
fn all_of_tags_any_of_accounts_payee_and_dates() {
    let (_t, store) = fixture_store();
    let exp = |s: Scope| store.five_numbers_over(&s).unwrap().total_expenses;

    let both = Scope { tags: vec!["trip:alps".into(), "kid:emma".into()], ..Scope::default() };
    assert_eq!(exp(both), dec!(400.00), "all-of: only the hotel carries both");

    let amex = Scope { accounts: vec!["liabilities:credit:amex".into()], ..Scope::default() };
    assert_eq!(exp(amex), dec!(1250.00), "everything charged to the card; the payment is a transfer");

    let partial = Scope { accounts: vec!["liabilities:credit:am".into()], ..Scope::default() };
    assert_eq!(exp(partial), Decimal::ZERO, "account trees, not string prefixes");

    // Transaction-level: the split's household leg comes along with its food leg.
    let food = Scope { accounts: vec!["expenses:food".into()], ..Scope::default() };
    assert_eq!(exp(food), dec!(305.00));

    let any = Scope { accounts: vec!["assets:cash".into(), "expenses:travel:air".into()], ..Scope::default() };
    assert_eq!(exp(any), dec!(605.00), "any-of accounts");

    let hotel = Scope { payee_contains: Some("HOTEL".into()), ..Scope::default() };
    assert_eq!(exp(hotel), dec!(350.00), "case-insensitive payee; refund nets");

    let dated = Scope { from: Some(date("2025-12-23")), to: Some(date("2026-01-02")), ..trip() };
    assert_eq!(exp(dated), dec!(450.00), "inclusive dates: hotel, refund, market");
}

#[test]
fn categories_and_accounts_and_together() {
    let (_t, store) = fixture_store();
    let exp = |s: Scope| store.five_numbers_over(&s).unwrap().total_expenses;
    // Food on the Amex: the market split and the groceries, not the cash coffee.
    let food_on_amex = Scope {
        categories: vec!["expenses:food".into()],
        accounts: vec!["liabilities:credit:amex".into()],
        ..Scope::default()
    };
    assert_eq!(exp(food_on_amex), dec!(300.00));
    // One any-of list would have widened instead: every Amex charge plus the coffee.
    let either = Scope { accounts: vec!["expenses:food".into(), "liabilities:credit:amex".into()], ..Scope::default() };
    assert_eq!(exp(either), dec!(1255.00));
    let any_category = Scope { categories: vec!["expenses:food".into(), "expenses:travel:air".into()], ..Scope::default() };
    assert_eq!(exp(any_category), dec!(905.00), "categories are any-of among themselves");
}

#[test]
fn a_non_budgeted_sink_stays_out_of_scoped_expenses() {
    let (_t, store) = fixture_store();
    let checking = Scope { accounts: vec!["assets:checking".into()], ..Scope::default() };
    let n = store.five_numbers_over(&checking).unwrap();
    assert_eq!(n.total_expenses, dec!(25.00), "the 401k leg is is_budgeted = false");
    assert_eq!(n.total_income, dec!(6040.00));
}

#[test]
fn scope_totals_break_a_tag_down_by_category_and_agree_with_five_numbers() {
    let (_t, store) = fixture_store();
    let t = store.scope_totals(&trip()).unwrap();
    assert_eq!(t.transactions, 6);
    assert_eq!(t.expenses, dec!(1075.00));
    assert_eq!(t.income, dec!(40.00));
    assert_eq!(t.expenses, store.five_numbers_over(&trip()).unwrap().total_expenses);
    assert_eq!(
        t.expense_categories,
        vec![
            ("expenses:travel:air".to_string(), dec!(600.00)),
            ("expenses:travel:lodging".to_string(), dec!(350.00)),
            ("expenses:food:groceries".to_string(), dec!(70.00)),
            ("expenses:household".to_string(), dec!(30.00)),
            ("expenses:transportation:train".to_string(), dec!(25.00)),
        ]
    );
    assert_eq!(t.income_categories, vec![("income:gifts".to_string(), dec!(40.00))]);
    assert_eq!((t.first, t.last), (Some(date("2025-12-22")), Some(date("2026-01-09"))), "the span a view must cover");
    let none = store.scope_totals(&Scope::tag("trip:nowhere")).unwrap();
    assert_eq!((none.transactions, none.first, none.last), (0, None, None));
}

#[test]
fn tag_summaries_count_transactions_and_net_expenses() {
    let (_t, store) = fixture_store();
    let all = store.tag_summaries(&Scope::default()).unwrap();
    let got: Vec<(String, usize, Decimal)> =
        all.into_iter().map(|s| (s.tag, s.transactions, s.expenses)).collect();
    assert_eq!(
        got,
        vec![("kid:emma".into(), 2, dec!(405.00)), ("trip:alps".into(), 6, dec!(1075.00))]
    );
    let y26: Vec<(String, usize, Decimal)> = store
        .tag_summaries(&year(2026))
        .unwrap()
        .into_iter()
        .map(|s| (s.tag, s.transactions, s.expenses))
        .collect();
    assert_eq!(y26, vec![("kid:emma".into(), 1, dec!(5.00)), ("trip:alps".into(), 3, dec!(125.00))]);
}

#[test]
fn an_invalid_scope_is_refused() {
    let (_t, store) = fixture_store();
    assert!(store.five_numbers_over(&Scope::tag("nocolon")).is_err());
    assert!(store.spending_by_category_scoped(&months(), 2, &Scope::tag("a b:c")).is_err());
}

#[test]
fn payee_matching_folds_case_beyond_ascii() {
    let (_t, mut store) = fixture_store();
    store
        .add_transaction(date("2026-01-04"), "BAHNHOF ZÜRICH", dec!(12.00), "assets:cash", "expenses:food:groceries", None) // made-up amount
        .unwrap();
    store
        .add_transaction(date("2026-01-04"), "café crème", dec!(3.00), "assets:cash", "expenses:food:coffee", None)
        .unwrap();
    let exp = |p: &str| {
        store
            .five_numbers_over(&Scope { payee_contains: Some(p.into()), ..Scope::default() })
            .unwrap()
            .total_expenses
    };
    assert_eq!(exp("zürich"), dec!(12.00), "lower-case query, upper-case payee"); // made-up amount
    assert_eq!(exp("Zürich"), dec!(12.00)); // made-up amount
    assert_eq!(exp("CAFÉ CRÈME"), dec!(3.00), "upper-case query, lower-case payee");
    assert_eq!(exp("zurich"), Decimal::ZERO, "case folds; accents still matter");
}

#[test]
fn transactions_in_scope_lists_what_the_aggregates_sum() {
    let (_t, store) = fixture_store();
    let ids = |s: &Scope| -> Vec<uuid::Uuid> {
        store.transactions_in_scope(s).unwrap().into_iter().map(|t| t.id).collect()
    };
    assert_eq!(ids(&trip()), vec![id(102), id(103), id(104), id(105), id(106), id(111)]);
    assert_eq!(ids(&trip()).len(), store.scope_totals(&trip()).unwrap().transactions);
    let dated = Scope { from: Some(date("2025-12-23")), to: Some(date("2026-01-02")), ..trip() };
    assert_eq!(ids(&dated), vec![id(103), id(104), id(105)]);

    // Unscoped and period-bounded, it is exactly export_transactions.
    let all: Vec<_> = store.export_transactions(None, None).unwrap().into_iter().map(|t| t.id).collect();
    assert_eq!(ids(&Scope::default()), all);
    let jan: Vec<_> = store.export_transactions(Some(2026), Some(1)).unwrap().into_iter().map(|t| t.id).collect();
    let jan_scope = Scope { from: Some(date("2026-01-01")), to: Some(date("2026-01-31")), ..Scope::default() };
    assert_eq!(ids(&jan_scope), jan);
    let full = store.transactions_in_scope(&trip()).unwrap();
    assert_eq!(full[0].postings.len(), 2, "postings come with the transaction");
}
