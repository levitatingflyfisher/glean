use chrono::NaiveDate;
use glean_core::index::LedgerIndex;
use glean_core::models::transaction::{Posting, Transaction};
use glean_core::parser::{accounts::parse_accounts_file, journal::parse_journal_file_with_tx_tags};
use glean_core::store::GleanStore;
use rust_decimal::Decimal;
use rust_decimal_macros::dec;
use std::path::Path;
use std::str::FromStr;
use uuid::Uuid;

fn make_single_posting_tx(
    id: u128,
    date: &str,
    account: &str,
    amount: &str,
    currency: &str,
) -> (Transaction, Vec<String>) {
    let amt = Decimal::from_str(amount).unwrap();
    let tx = Transaction {
        id: Uuid::from_u128(id),
        date: NaiveDate::parse_from_str(date, "%Y-%m-%d").unwrap(),
        payee: "test-payee".into(),
        description: None,
        reviewed: false,
        reviewed_by: None,
        transfer_pair: None,
        reimburses: None,
        import_source: None,
        import_file: None,
        import_line: None,
        import_batch: None,
        auto_categorized: false,
        notes: None,
        journal_file: "/dev/null".into(),
        journal_line: 1,
        postings: vec![Posting {
            account: account.into(),
            amount: amt,
            currency: currency.into(),
            tags: vec![],
            balance_assertion: None,
        }],
    };
    (tx, vec![])
}

#[test]
fn index_loads_fixture_transactions_and_account_flags() {
    let accounts = parse_accounts_file(Path::new("tests/sample/accounts.journal")).unwrap();
    let txns = parse_journal_file_with_tx_tags(
        Path::new("tests/sample/simple.journal"),
        Path::new("tests/sample"),
    )
    .unwrap();
    let index = LedgerIndex::build(&accounts, txns).unwrap();

    assert_eq!(index.transactions.len(), 4);
    assert_eq!(index.postings.len(), 8);
    assert!(!index.catalog.is_budgeted("assets:retirement:sample-401k"));
}

#[test]
fn sum_postings_by_prefix_monthly_groups_by_month_and_matches_any_prefix() {
    let txns = vec![
        make_single_posting_tx(1, "2026-01-05", "expenses:food:groceries", "100.00", "USD"),
        make_single_posting_tx(2, "2026-01-12", "expenses:food:restaurants", "25.50", "USD"),
        make_single_posting_tx(3, "2026-01-15", "expenses:rent", "1500.00", "USD"),
        make_single_posting_tx(4, "2026-02-03", "expenses:food:groceries", "60.00", "USD"),
    ];
    let index = LedgerIndex::build(&[], txns).unwrap();
    let prefixes = vec![
        "expenses:food:groceries".to_string(),
        "expenses:food:restaurants".to_string(),
    ];
    let got = index.sum_postings_by_prefix_monthly(
        &prefixes,
        NaiveDate::from_ymd_opt(2026, 1, 1).unwrap(),
        NaiveDate::from_ymd_opt(2026, 2, 28).unwrap(),
        false,
    );

    assert_eq!(got.get("2026-01").copied(), Some(dec!(125.50)));
    assert_eq!(got.get("2026-02").copied(), Some(dec!(60.00)));
    assert_eq!(got.len(), 2);
}

#[test]
fn sum_postings_by_prefix_monthly_omits_zero_rows_and_handles_empty_prefixes() {
    let index = LedgerIndex::build(
        &[],
        vec![make_single_posting_tx(1, "2026-03-05", "expenses:food", "40.00", "USD")],
    )
    .unwrap();

    let got = index.sum_postings_by_prefix_monthly(
        &["expenses:food".to_string()],
        NaiveDate::from_ymd_opt(2026, 1, 1).unwrap(),
        NaiveDate::from_ymd_opt(2026, 3, 31).unwrap(),
        false,
    );
    assert!(!got.contains_key("2026-01"));
    assert!(!got.contains_key("2026-02"));
    assert_eq!(got.get("2026-03").copied(), Some(dec!(40.00)));

    let empty = index.sum_postings_by_prefix_monthly(
        &[],
        NaiveDate::from_ymd_opt(2026, 1, 1).unwrap(),
        NaiveDate::from_ymd_opt(2026, 12, 31).unwrap(),
        false,
    );
    assert!(empty.is_empty());
}

#[test]
fn sum_postings_by_prefix_monthly_includes_both_boundaries() {
    let index = LedgerIndex::build(
        &[],
        vec![
            make_single_posting_tx(1, "2026-01-01", "expenses:food", "10.00", "USD"),
            make_single_posting_tx(2, "2026-01-31", "expenses:food", "20.00", "USD"),
        ],
    )
    .unwrap();
    let got = index.sum_postings_by_prefix_monthly(
        &["expenses:food".to_string()],
        NaiveDate::from_ymd_opt(2026, 1, 1).unwrap(),
        NaiveDate::from_ymd_opt(2026, 1, 31).unwrap(),
        false,
    );
    assert_eq!(got.get("2026-01").copied(), Some(dec!(30.00)));
}

#[test]
fn has_multiple_currencies_detects_mixed_commodities() {
    let empty = LedgerIndex::build(&[], vec![]).unwrap();
    assert!(!empty.has_multiple_currencies());

    let single = LedgerIndex::build(
        &[],
        vec![
            make_single_posting_tx(1, "2026-01-05", "expenses:food", "50.00", "USD"),
            make_single_posting_tx(2, "2026-01-06", "assets:checking", "-50.00", "USD"),
        ],
    )
    .unwrap();
    assert!(!single.has_multiple_currencies());

    let mixed = LedgerIndex::build(
        &[],
        vec![
            make_single_posting_tx(1, "2026-01-05", "expenses:food", "50.00", "USD"),
            make_single_posting_tx(2, "2026-01-06", "expenses:food", "10.00", "EUR"),
        ],
    )
    .unwrap();
    assert!(mixed.has_multiple_currencies());
}

#[test]
fn posting_tags_round_trip_through_index() {
    let dir = tempfile::tempdir().unwrap();
    let journal = dir.path().join("2026.journal");
    std::fs::write(
        &journal,
        "2026-01-05 * Souvenir Shop\n\
         \x20   ; glean-id: 11111111-1111-4111-8111-111111111111\n\
         \x20   expenses:travel:gifts    $40.00  ; kid:emma, trip:utah\n\
         \x20   assets:checking:chase   -$40.00\n",
    )
    .unwrap();

    let txns = parse_journal_file_with_tx_tags(&journal, dir.path()).unwrap();
    let index = LedgerIndex::build(&[], txns).unwrap();

    let found = index.get_transactions_for_period(Some(2026), Some(1));
    assert_eq!(found.len(), 1);
    let tx = &found[0];
    assert_eq!(tx.postings.len(), 2);

    let tagged = tx
        .postings
        .iter()
        .find(|p| p.account == "expenses:travel:gifts")
        .unwrap();
    let mut tags = tagged.tags.clone();
    tags.sort();
    assert_eq!(tags, vec!["kid:emma".to_string(), "trip:utah".to_string()]);
    assert!(tx.matches_query("kid:emma"));
    assert!(tx.matches_query("trip:utah"));
}

#[test]
fn duplicate_glean_id_across_two_journals_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("glean.toml"),
        "[tithing]\nbase_accounts = [\"income:salary\"]\nexclude_accounts = []\nrate = 0.10\n",
    )
    .unwrap();
    std::fs::write(
        dir.path().join("january.journal"),
        "2026-01-05 * Grocery Run\n\
         \x20   ; glean-id: 33333333-3333-4333-8333-333333333333\n\
         \x20   expenses:food:groceries     $50.00\n\
         \x20   assets:checking:chase      -$50.00\n",
    )
    .unwrap();
    std::fs::write(
        dir.path().join("february.journal"),
        "2026-02-05 * Grocery Run\n\
         \x20   ; glean-id: 33333333-3333-4333-8333-333333333333\n\
         \x20   expenses:food:groceries     $75.00\n\
         \x20   assets:checking:chase      -$75.00\n",
    )
    .unwrap();

    let err = GleanStore::from_dir(dir.path())
        .err()
        .expect("duplicate glean-id must fail");
    let msg = err.to_string();
    assert!(msg.contains("duplicate glean-id"), "got {msg:?}");
    assert!(msg.contains("33333333-3333-4333-8333-333333333333"));
    assert!(msg.contains("january.journal") && msg.contains("february.journal"));
}

#[test]
fn spending_by_category_and_year_break_ties_deterministically() {
    let index = LedgerIndex::build(
        &[],
        vec![
            make_single_posting_tx(1, "2026-01-05", "expenses:mmm:one", "100.00", "USD"),
            make_single_posting_tx(2, "2026-01-06", "expenses:zzz:two", "100.00", "USD"),
            make_single_posting_tx(3, "2026-01-07", "expenses:aaa:three", "100.00", "USD"),
            make_single_posting_tx(4, "2026-01-08", "expenses:nnn:four", "500.00", "USD"),
        ],
    )
    .unwrap();

    let expected = vec![
        ("expenses:nnn".to_string(), dec!(500.00)),
        ("expenses:aaa".to_string(), dec!(100.00)),
        ("expenses:mmm".to_string(), dec!(100.00)),
        ("expenses:zzz".to_string(), dec!(100.00)),
    ];
    assert_eq!(index.spending_by_category(2026, 1), expected);
    assert_eq!(index.spending_by_year(2026), expected);
}

#[test]
fn gl02_multi_leg_recategorize_matches_fresh_reload_without_divergence() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("glean.toml"),
        "[tithing]\nbase_accounts = [\"income:salary\"]\nexclude_accounts = []\nrate = 0.0\n",
    )
    .unwrap();
    // Two postings on the same transaction share `expenses:uncategorized`.
    // Rewriting replaces only the first posting in the journal; the live index
    // must match a fresh reload from disk (no multi-row SQL UPDATE drift).
    std::fs::write(
        dir.path().join("2026.journal"),
        "2026-03-10 ! Multi-leg Store\n\
         \x20   ; glean-id: 44444444-4444-4444-8444-444444444444\n\
         \x20   expenses:uncategorized    $30.00\n\
         \x20   expenses:uncategorized    $20.00\n\
         \x20   assets:checking:chase    -$50.00\n",
    )
    .unwrap();

    let mut store = GleanStore::from_dir(dir.path()).unwrap();
    let tx_id = Uuid::parse_str("44444444-4444-4444-8444-444444444444").unwrap();
    store
        .recategorize_posting(tx_id, "expenses:uncategorized", "expenses:food:groceries")
        .unwrap();

    let live_cats = store.category_spending(2026, 3).unwrap();
    let live_five = store.five_numbers(2026, 3).unwrap();

    let reloaded = GleanStore::from_dir(dir.path()).unwrap();
    let fresh_cats = reloaded.category_spending(2026, 3).unwrap();
    let fresh_five = reloaded.five_numbers(2026, 3).unwrap();

    assert_eq!(live_cats, fresh_cats);
    assert_eq!(live_five.total_expenses, fresh_five.total_expenses);
    assert_eq!(live_five.total_income, fresh_five.total_income);
    assert_eq!(live_five.net_cash_flow, fresh_five.net_cash_flow);
    assert_eq!(live_five.net_worth, fresh_five.net_worth);
    assert_eq!(
        live_cats,
        vec![
            ("expenses:food".to_string(), dec!(30.00)),
            ("expenses:uncategorized".to_string(), dec!(20.00)),
        ]
    );
}

#[test]
fn same_day_transactions_preserve_journal_file_and_line_order() {
    let dir = tempfile::tempdir().unwrap();
    // Earlier line deliberately carries a lexicographically LARGER UUID than
    // the later line so sorting by (date, id) would reverse journal order.
    let first_id = Uuid::parse_str("ffffffff-ffff-4fff-8fff-ffffffffffff").unwrap();
    let second_id = Uuid::parse_str("00000000-0000-4000-8000-000000000001").unwrap();
    let other_file_id = Uuid::parse_str("00000000-0000-4000-8000-000000000000").unwrap();

    let a_journal = dir.path().join("01-a.journal");
    std::fs::write(
        &a_journal,
        format!(
            "2026-04-10 * Morning Coffee\n\
             \x20   ; glean-id: {first_id}\n\
             \x20   expenses:food:coffee     $5.00\n\
             \x20   assets:checking:main    -$5.00\n\
             \n\
             2026-04-10 * Afternoon Groceries\n\
             \x20   ; glean-id: {second_id}\n\
             \x20   expenses:food:groceries  $40.00\n\
             \x20   assets:checking:main    -$40.00\n"
        ),
    )
    .unwrap();

    let b_journal = dir.path().join("02-b.journal");
    std::fs::write(
        &b_journal,
        format!(
            "2026-04-10 * Evening Fuel\n\
             \x20   ; glean-id: {other_file_id}\n\
             \x20   expenses:auto:fuel       $35.00\n\
             \x20   assets:checking:main    -$35.00\n"
        ),
    )
    .unwrap();

    // Feed files in reverse order to prove LedgerIndex::build itself enforces
    // deterministic (date, journal_file, journal_line, id) ordering.
    let mut txns = parse_journal_file_with_tx_tags(&b_journal, dir.path()).unwrap();
    txns.extend(parse_journal_file_with_tx_tags(&a_journal, dir.path()).unwrap());

    let index = LedgerIndex::build(&[], txns).unwrap();
    let ordered_ids: Vec<Uuid> = index.transactions.iter().map(|t| t.id).collect();
    assert_eq!(
        ordered_ids,
        vec![first_id, second_id, other_file_id],
        "same-day transactions must sort by (date, journal_file, journal_line, id)"
    );
}
