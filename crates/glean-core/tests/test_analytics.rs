use glean_core::store::GleanStore;
use rust_decimal_macros::dec;
use std::path::Path;

fn fixture_store() -> GleanStore {
    GleanStore::from_dir(Path::new("tests/sample")).unwrap()
}

#[test]
fn five_numbers_income_march_2026() {
    let store = fixture_store();
    let nums = store.five_numbers(2026, 3).unwrap();
    assert_eq!(nums.total_income, dec!(4000.00));
}

#[test]
fn five_numbers_expenses_excludes_non_budgeted_accounts() {
    let store = fixture_store();
    let nums = store.five_numbers(2026, 3).unwrap();
    // Groceries $150.00 + Tithing $400.00 = $550.00
    // The 401k transfer moves money between assets, so it is not spending.
    assert_eq!(nums.total_expenses, dec!(550.00));
}

#[test]
fn five_numbers_net_cash_flow() {
    let store = fixture_store();
    let nums = store.five_numbers(2026, 3).unwrap();
    assert_eq!(nums.net_cash_flow, dec!(3450.00));
}

#[test]
fn five_numbers_savings_rate_is_approx_86_percent() {
    let store = fixture_store();
    let nums = store.five_numbers(2026, 3).unwrap();
    // 3450.00 / 4000.00 = 0.8625
    assert!(nums.savings_rate > dec!(0.862) && nums.savings_rate < dec!(0.863));
}

#[test]
fn five_numbers_net_worth_includes_only_assets_and_liabilities() {
    let store = fixture_store();
    let nums = store.five_numbers(2026, 3).unwrap();
    // checking $3200 + retirement $400 + card -$150.00 = $3450.00
    // income:salary and expenses:* are excluded from net worth
    assert_eq!(nums.net_worth, dec!(3450.00));
}

#[test]
fn tithing_base_is_salary_income() {
    let store = fixture_store();
    let status = store.tithing_status(2026).unwrap();
    assert_eq!(status.base, dec!(4000.00));
}

#[test]
fn tithing_owed_is_ten_percent_of_base() {
    let store = fixture_store();
    let status = store.tithing_status(2026).unwrap();
    assert_eq!(status.owed, dec!(400.00));
}

#[test]
fn tithing_paid_matches_giving_category() {
    let store = fixture_store();
    let status = store.tithing_status(2026).unwrap();
    assert_eq!(status.paid, dec!(400.00));
}

#[test]
fn tithing_balance_is_zero() {
    let store = fixture_store();
    let status = store.tithing_status(2026).unwrap();
    assert_eq!(status.balance, dec!(0.00));
}

#[test]
fn category_spending_groups_by_top_two_levels() {
    let store = fixture_store();
    let cats = store.category_spending(2026, 3).unwrap();
    // Fixture has: expenses:food:groceries $150.00, expenses:giving:tithing $400.00
    // Grouped: expenses:giving $400, expenses:food $150.00
    assert!(cats.len() >= 2);
    let giving = cats.iter().find(|(k, _)| k == "expenses:giving").map(|(_, v)| *v);
    assert_eq!(giving, Some(dec!(400.00)));
}

#[test]
fn category_spending_excludes_non_budgeted_expense_accounts() {
    // Build a minimal temp store with an expense account marked is_budgeted=false.
    // This verifies the COALESCE(a.is_budgeted, 1) = 1 SQL filter in spending_by_category.
    use std::fs;
    use tempfile::tempdir;

    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), r#"
[tithing]
base_accounts = ["income:salary"]
exclude_accounts = []
rate = 0.10

[sync]
journal_dir = "."
cache_path = ":memory:"
"#).unwrap();

    // Two expense postings: one budgeted, one non-budgeted
    fs::write(dir.path().join("march.journal"), "
2026-03-01 * Groceries
    ; glean-id: aaaaaaaa-aaaa-4aaa-aaaa-aaaaaaaaaaaa
    expenses:food:groceries    $100.00
    assets:checking:chase     -$100.00

2026-03-02 * Internal Transfer
    ; glean-id: bbbbbbbb-bbbb-4bbb-bbbb-bbbbbbbbbbbb
    expenses:internal:sweep    $50.00
    assets:checking:chase     -$50.00
").unwrap();

    // Mark the internal expense account as non-budgeted
    fs::write(dir.path().join("accounts.journal"), "
account expenses:internal:sweep
    ; glean-is-budgeted: false
").unwrap();

    let store = GleanStore::from_dir(dir.path()).unwrap();
    let cats = store.category_spending(2026, 3).unwrap();

    // expenses:food should appear
    let food = cats.iter().find(|(k, _)| k == "expenses:food").map(|(_, v)| *v);
    assert_eq!(food, Some(dec!(100.00)), "budgeted expense account must appear");

    // expenses:internal must NOT appear — is_budgeted: false excludes it
    let internal = cats.iter().find(|(k, _)| k == "expenses:internal");
    assert!(internal.is_none(), "non-budgeted expense account must be excluded from category_spending");
}

#[test]
fn account_balances_includes_checking() {
    let store = fixture_store();
    let balances = store.account_balances().unwrap();
    // checking: +4000 (salary) - 400 (401k) - 400 (tithing) = +3200
    let checking = balances.iter().find(|(k, _)| k == "assets:checking:example-bank").map(|(_, v)| *v);
    assert_eq!(checking, Some(dec!(3200.00)));
}

#[test]
fn account_balances_includes_liability() {
    let store = fixture_store();
    let balances = store.account_balances().unwrap();
    // Card: -$150.00 (Corner Grocery charge)
    let cc = balances.iter().find(|(k, _)| k == "liabilities:credit:sample-card").map(|(_, v)| *v);
    assert_eq!(cc, Some(dec!(-150.00)));
}

#[test]
fn five_numbers_year_matches_single_month_sum() {
    // Fixture only has March 2026 data, so year 2026 totals == month 3 totals
    let store = fixture_store();
    let month = store.five_numbers(2026, 3).unwrap();
    let year  = store.five_numbers_year(2026).unwrap();
    assert_eq!(year.total_income,   month.total_income,   "year income == march income");
    assert_eq!(year.total_expenses, month.total_expenses, "year expenses == march expenses");
    assert_eq!(year.net_worth, month.net_worth, "net worth is all-time, same either way");
}

#[test]
fn category_spending_year_matches_single_month() {
    let store = fixture_store();
    let month = store.category_spending(2026, 3).unwrap();
    let year  = store.category_spending_year(2026).unwrap();
    assert_eq!(year.len(), month.len());
    for ((yr_cat, yr_amt), (mo_cat, mo_amt)) in year.iter().zip(month.iter()) {
        assert_eq!(yr_cat, mo_cat);
        assert_eq!(yr_amt, mo_amt);
    }
}

#[test]
fn category_spending_year_empty_for_different_year() {
    let store = fixture_store();
    let result = store.category_spending_year(2025).unwrap();
    assert!(result.is_empty(), "no data for 2025");
}

#[test]
fn transactions_with_tag_returns_matching() {
    use std::fs;
    use tempfile::tempdir;

    let dir = tempdir().unwrap();
    let journal_file = dir.path().join("2026/03-march.journal");
    fs::create_dir_all(journal_file.parent().unwrap()).unwrap();
    fs::write(&journal_file, r#"
2026-03-20 * Dimestore
    ; glean-id: 00000000-0000-4000-a000-000000000099
    ; glean-import-source: manual
    ; glean-reviewed: true
    expenses:food:groceries  $45.00  ; kid:robin, household
    assets:checking:chase  -$45.00

2026-03-21 * Amazon
    ; glean-id: 00000000-0000-4000-a000-000000000098
    ; glean-import-source: manual
    ; glean-reviewed: true
    expenses:shopping  $30.00
    assets:checking:chase  -$30.00
"#).unwrap();

    fs::write(dir.path().join("accounts.journal"), "account assets:checking:chase\n").unwrap();
    fs::write(dir.path().join("glean.toml"), "[tithing]\nbase_accounts = [\"income:salary\"]\nexclude_accounts = []\nrate = 0.10\n\n[sync]\njournal_dir = \".\"\ncache_path = \":memory:\"\n").unwrap();

    let store = glean_core::store::GleanStore::from_dir(dir.path()).unwrap();

    let tagged = store.transactions_with_tag("kid:robin").unwrap();
    assert_eq!(tagged.len(), 1, "exactly one transaction tagged kid:robin");
    assert_eq!(tagged[0].payee, "Dimestore");

    let household = store.transactions_with_tag("household").unwrap();
    assert_eq!(household.len(), 1, "exactly one transaction tagged household");
    assert_eq!(household[0].payee, "Dimestore");
}

#[test]
fn transactions_with_tag_returns_empty_for_unknown_tag() {
    let store = fixture_store();
    let result = store.transactions_with_tag("nonexistent:tag").unwrap();
    assert!(result.is_empty(), "no transactions with a nonexistent tag");
}

#[test]
fn tithing_with_no_base_income_is_a_distinct_state() {
    // The live-audit failure: the paycheck landed in income:uncategorized, so no
    // posting matched base_accounts, base summed to 0, owed = 0, and every surface
    // read 0/0 as "paid ahead" / "100% paid". That is not success; it is "no
    // income recorded yet", and the core must say so.
    use std::fs;
    use tempfile::tempdir;

    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), r#"
[tithing]
base_accounts = ["income:salary"]
exclude_accounts = []
rate = 0.10

[sync]
journal_dir = "."
cache_path = ":memory:"
"#).unwrap();
    fs::write(dir.path().join("march.journal"), "
2026-03-01 ! PAYROLL DIRECT DEPOSIT
    ; glean-id: cccccccc-cccc-4ccc-cccc-cccccccccccc
    assets:checking:chase      $5000.00
    income:uncategorized      -$5000.00

2026-03-15 * Church
    ; glean-id: dddddddd-dddd-4ddd-dddd-dddddddddddd
    expenses:giving:tithing     $50.00
    assets:checking:chase      -$50.00
").unwrap();

    let store = GleanStore::from_dir(dir.path()).unwrap();
    let status = store.tithing_status(2026).unwrap();
    assert_eq!(status.base, dec!(0));
    assert!(status.no_base_income, "zero base must be reported as no income, not as paid");

    // Guard: a real base must not trip the state.
    let real = fixture_store().tithing_status(2026).unwrap();
    assert!(!real.no_base_income, "a $4000 base is income");
}
