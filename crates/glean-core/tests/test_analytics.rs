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

/// The income statement — Spread out, with nothing tagged — which is what
/// Five Numbers counted before the basis existed.
fn spread() -> glean_core::scope::Scope {
    glean_core::scope::Scope::default().with_basis(glean_core::scope::Basis::Spread)
}

#[test]
fn five_numbers_net_cash_flow() {
    let store = fixture_store();
    let nums = store.five_numbers_scoped(2026, 3, &spread()).unwrap();
    assert_eq!(nums.net_cash_flow, dec!(3450.00));
}

#[test]
fn five_numbers_savings_rate_is_approx_86_percent() {
    let store = fixture_store();
    let nums = store.five_numbers_scoped(2026, 3, &spread()).unwrap();
    // 3450.00 / 4000.00 = 0.8625
    assert!(nums.savings_rate > dec!(0.862) && nums.savings_rate < dec!(0.863));
}

/// As paid (the default) counts the $400 moved from checking into the
/// 401k -- an off-budget investment -- as saving, not a big purchase
/// (investing is saving). Before, it was a Big purchase and Cash Flow read
/// 3050.00. Spending itself is unchanged.
#[test]
fn as_paid_counts_the_move_into_the_401k_as_saving_not_a_big_purchase() {
    let store = fixture_store();
    let nums = store.five_numbers(2026, 3).unwrap();
    assert_eq!(nums.total_income, dec!(4000.00));
    assert_eq!(nums.total_expenses, dec!(550.00));
    assert_eq!(nums.big_purchases, dec!(0));
    assert_eq!(nums.net_cash_flow, dec!(3450.00));
    let spread = store.five_numbers_scoped(2026, 3, &spread()).unwrap();
    assert_eq!(spread.big_purchases, dec!(0));
    assert_eq!(nums.net_worth, spread.net_worth, "net worth is the same under both bases");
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
    // Net worth is now bounded (report `C:C-01`) — the yearly figure is as of
    // 2026-12-31 and the monthly one as of 2026-03-31. They coincide here only
    // because the fixture holds nothing after March 2026; see the
    // `c_01_net_worth_*` tests for the general case.
    assert_eq!(year.net_worth, month.net_worth, "fixture has no posting after March 2026");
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
    ; glean-id: 10000000-0000-4000-8000-000000000099
    ; glean-import-source: manual
    ; glean-reviewed: true
    expenses:food:groceries  $45.00  ; kid:robin, household
    assets:checking:chase  -$45.00

2026-03-21 * Amazon
    ; glean-id: 10000000-0000-4000-8000-000000000098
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

// ── A-DB-4: net worth ignored a bare `assets` / `liabilities` account ──────

/// `net_worth_balances` matched `LIKE 'assets:%' OR LIKE 'liabilities:%'`, so a
/// top-level account with no colon — the shape an opening-balance entry most
/// often takes — matched neither and its whole balance vanished from one of the
/// Five Numbers. hledger's `bal assets` counts it, and so do glean's own
/// hierarchical prefix sums elsewhere (report `A:A-DB-4`).
#[test]
fn a_db_4_net_worth_counts_a_bare_assets_or_liabilities_account() {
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

    fs::write(dir.path().join("january.journal"), "
2026-01-01 * Opening Balances
    ; glean-id: cccccccc-cccc-4ccc-8ccc-cccccccccccc
    assets                      $5000.00
    liabilities                 -$300.00
    equity:opening-balances    -$4700.00
").unwrap();

    let store = GleanStore::from_dir(dir.path()).unwrap();
    let nums = store.five_numbers(2026, 1).unwrap();
    // assets $5000 + liabilities -$300 = $4700. equity is not a balance-sheet
    // account glean tracks for net worth, so it must not be counted.
    assert_eq!(
        nums.net_worth,
        dec!(4700.00),
        "a bare `assets`/`liabilities` account belongs in net worth"
    );
}

/// The subtree case must keep working — the widened predicate must not start
/// matching a look-alike like `assetsX` or `liabilities-old`.
#[test]
fn a_db_4_net_worth_does_not_match_a_look_alike_account() {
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

    fs::write(dir.path().join("january.journal"), "
2026-01-01 * Opening Balances
    ; glean-id: dddddddd-dddd-4ddd-8ddd-dddddddddddd
    assets:checking:chase       $1000.00
    assetsX                      $1000.00
    equity:opening-balances    -$2000.00  ; made-up amount
").unwrap();

    let store = GleanStore::from_dir(dir.path()).unwrap();
    let nums = store.five_numbers(2026, 1).unwrap();
    assert_eq!(nums.net_worth, dec!(1000.00), "`assetsX` is a different account");
}

// ── C-01: net worth is printed under a month header, so bound it to the month ─

fn write_two_month_store(dir: &std::path::Path) {
    use std::fs;
    fs::write(dir.join("glean.toml"), r#"
[tithing]
base_accounts = ["income:salary"]
exclude_accounts = []
rate = 0.10

[sync]
journal_dir = "."
cache_path = ":memory:"
"#).unwrap();

    fs::write(dir.join("book.journal"), "
2026-01-10 * Opening Balance
    ; glean-id: eeeeeeee-eeee-4eee-8eee-eeeeeeeeeeee
    assets:checking:chase       $900.00
    equity:opening-balances    -$900.00

2026-02-14 * Bonus
    ; glean-id: ffffffff-ffff-4fff-8fff-ffffffffffff
    assets:checking:chase      $5000.00
    income:salary             -$5000.00
").unwrap();
}

/// `net_worth_balances` had no `JOIN transactions` and no `WHERE t.date`, so it
/// summed every asset/liability posting ever recorded and printed the answer
/// under a `=== YYYY MM ===` header. Every historical month reported the same
/// all-time figure. hledger's `bal ^assets ^liabilities -e 2026-02-01 -N` is
/// the reference; `analytics/reports.rs net_worth_monthly` already bounds the
/// same question correctly (report `C:C-01`).
#[test]
fn c_01_net_worth_for_a_month_excludes_a_later_posting() {
    let dir = tempfile::tempdir().unwrap();
    write_two_month_store(dir.path());
    let store = GleanStore::from_dir(dir.path()).unwrap();

    let jan = store.five_numbers(2026, 1).unwrap();
    assert_eq!(
        jan.net_worth,
        dec!(900.00),
        "January's net worth must not include February's $5000"
    );

    let feb = store.five_numbers(2026, 2).unwrap();
    assert_eq!(feb.net_worth, dec!(5900.00), "February is cumulative through the month");
}

/// A posting on the last day of the month is inside the bound; the bound is
/// exclusive of the first day of the following month.
#[test]
fn c_01_net_worth_month_bound_includes_the_last_day() {
    use std::fs;
    let dir = tempfile::tempdir().unwrap();
    write_two_month_store(dir.path());
    fs::write(dir.path().join("edge.journal"), "
2026-01-31 * Last Day Deposit
    ; glean-id: 12121212-1212-4121-8121-121212121212
    assets:checking:chase        $75.00
    income:salary               -$75.00

2026-02-01 * First Day Deposit
    ; glean-id: 13131313-1313-4131-8131-131313131313
    assets:checking:chase        $11.00  ; made-up amount
    income:salary               -$11.00  ; made-up amount
").unwrap();

    let store = GleanStore::from_dir(dir.path()).unwrap();
    let jan = store.five_numbers(2026, 1).unwrap();
    assert_eq!(jan.net_worth, dec!(975.00), "01-31 is in January, 02-01 is not");
}

/// The December bound rolls into the next year rather than asking for month 13.
#[test]
fn c_01_net_worth_december_bound_rolls_into_the_next_year() {
    use std::fs;
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("glean.toml"), r#"
[tithing]
base_accounts = ["income:salary"]
exclude_accounts = []
rate = 0.10

[sync]
journal_dir = "."
cache_path = ":memory:"
"#).unwrap();
    fs::write(dir.path().join("dec.journal"), "
2025-12-31 * December Deposit
    ; glean-id: 14141414-1414-4141-8141-141414141414
    assets:checking:chase       $200.00
    income:salary              -$200.00

2026-01-02 * January Deposit
    ; glean-id: 15151515-1515-4151-8151-151515151515
    assets:checking:chase       $300.00
    income:salary              -$300.00
").unwrap();

    let store = GleanStore::from_dir(dir.path()).unwrap();
    assert_eq!(store.five_numbers(2025, 12).unwrap().net_worth, dec!(200.00));
    assert_eq!(store.five_numbers(2026, 1).unwrap().net_worth, dec!(500.00));
}

/// The yearly figure gets the analogous bound: everything through 12-31 of the
/// requested year, nothing from the next one.
#[test]
fn c_01_net_worth_year_is_bounded_to_the_year() {
    use std::fs;
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("glean.toml"), r#"
[tithing]
base_accounts = ["income:salary"]
exclude_accounts = []
rate = 0.10

[sync]
journal_dir = "."
cache_path = ":memory:"
"#).unwrap();
    fs::write(dir.path().join("years.journal"), "
2025-06-01 * 2025 Deposit
    ; glean-id: 16161616-1616-4161-8161-161616161616
    assets:checking:chase       $400.00
    income:salary              -$400.00

2026-06-01 * 2026 Deposit
    ; glean-id: 17171717-1717-4171-8171-171717171717
    assets:checking:chase       $600.00
    income:salary              -$600.00
").unwrap();

    let store = GleanStore::from_dir(dir.path()).unwrap();
    assert_eq!(store.five_numbers_year(2025).unwrap().net_worth, dec!(400.00));
    assert_eq!(store.five_numbers_year(2026).unwrap().net_worth, dec!(1000.00));
}

// ── A-DB-3 ≡ C-02: the category breakdown dropped refunds, the headline did not ─

fn write_refund_store(dir: &std::path::Path) {
    use std::fs;
    fs::write(dir.join("glean.toml"), r#"
[tithing]
base_accounts = ["income:salary"]
exclude_accounts = []
rate = 0.10

[sync]
journal_dir = "."
cache_path = ":memory:"
"#).unwrap();

    fs::write(dir.join("january.journal"), "
2026-01-05 * Grocery Run
    ; glean-id: 21212121-2121-4121-8121-212121212121
    expenses:food:groceries     $100.00
    assets:checking:chase      -$100.00

2026-01-09 * Grocery Return
    ; glean-id: 22222222-2222-4222-8222-222222222222
    expenses:food:groceries     -$20.00
    assets:checking:chase        $20.00
").unwrap();
}

/// `spending_by_category` skipped every posting with `amt <= 0`, so a refund
/// vanished from the bars while `sum_postings_for_month` — the Expenses
/// headline printed beside them — netted it out. The two numbers on one screen
/// disagreed by the refund, with nothing to explain the gap (report
/// `A:A-DB-3` ≡ `C:C-02`). hledger's `bal -p 2026-01 expenses` says $80.00.
#[test]
fn a_db_3_a_refund_reduces_its_category_and_the_sum_matches_the_headline() {
    let dir = tempfile::tempdir().unwrap();
    write_refund_store(dir.path());
    let store = GleanStore::from_dir(dir.path()).unwrap();

    let cats = store.category_spending(2026, 1).unwrap();
    let food = cats.iter().find(|(k, _)| k == "expenses:food").map(|(_, v)| *v);
    assert_eq!(food, Some(dec!(80.00)), "the refund must reduce the category total");

    let headline = store.five_numbers(2026, 1).unwrap().total_expenses;
    let sum: rust_decimal::Decimal = cats.iter().map(|(_, v)| *v).sum();
    assert_eq!(
        sum, headline,
        "the bars must sum to the Expenses figure printed beside them"
    );
}

/// The same guard was in `spending_by_year`.
#[test]
fn a_db_3_a_refund_reduces_its_category_for_the_year_too() {
    let dir = tempfile::tempdir().unwrap();
    write_refund_store(dir.path());
    let store = GleanStore::from_dir(dir.path()).unwrap();

    let cats = store.category_spending_year(2026).unwrap();
    let food = cats.iter().find(|(k, _)| k == "expenses:food").map(|(_, v)| *v);
    assert_eq!(food, Some(dec!(80.00)));
}

/// A category that nets to zero or below over the period is not a spending bar,
/// so it is filtered out of the breakdown — the guard moves from the individual
/// posting to the resulting category. (Such a category is still counted in the
/// Expenses headline, so the sum-equals-headline invariant above holds only
/// while every category nets positive.)
#[test]
fn a_db_3_a_category_that_nets_to_zero_or_below_is_not_a_bar() {
    use std::fs;
    let dir = tempfile::tempdir().unwrap();
    write_refund_store(dir.path());
    fs::write(dir.path().join("overrefund.journal"), "
2026-01-11 * Electronics Purchase
    ; glean-id: 23232323-2323-4232-8232-232323232323
    expenses:gadgets:phone       $50.00
    assets:checking:chase       -$50.00

2026-01-20 * Electronics Full Refund
    ; glean-id: 24242424-2424-4242-8242-242424242424
    expenses:gadgets:phone      -$50.00
    assets:checking:chase        $50.00
").unwrap();

    let store = GleanStore::from_dir(dir.path()).unwrap();
    let cats = store.category_spending(2026, 1).unwrap();
    assert!(
        !cats.iter().any(|(k, _)| k == "expenses:gadgets"),
        "a category that nets to zero is not spending; got {cats:?}"
    );
    assert!(cats.iter().any(|(k, v)| k == "expenses:food" && *v == dec!(80.00)));
}

// ── A-MONEY-2 (≡ C-15): a negative zero was shown to the user ───────────────

/// `rust_decimal`'s `Neg` flips the sign flag unconditionally, so
/// `let total_income = -income_raw;` over a month with no income produced a
/// negative zero. It printed `Income  -0` on the monthly report, serialised as
/// `"income": "-0"` for any machine reading the `--json` surface, and rendered
/// `$-0.00` on the TUI dashboard — a form `fmt_usd`'s own sign test cannot
/// catch, because `-0 < 0` is false.
///
/// Normalised at the call site only: `money` / `rust_decimal` semantics are
/// untouched, and other call sites depend on the port matching them
/// (report `A:A-MONEY-2`, per standing-decisions A6).
fn negative_zero_fixture() -> (tempfile::TempDir, GleanStore) {
    use std::fs;
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), r#"
[tithing]
base_accounts = ["income:salary"]
exclude_accounts = []
rate = 0.10

[sync]
journal_dir = "."
cache_path = ":memory:"
"#).unwrap();
    // A month with an expense and no income at all.
    fs::write(dir.path().join("january.journal"), "
2026-01-05 * Groceries
    expenses:food:groceries     $100.00
    assets:checking            -$100.00
").unwrap();
    let store = GleanStore::from_dir(dir.path()).unwrap();
    (dir, store)
}

/// Mirrors `glean-cli`'s TUI `fmt_usd`, which branches on `rounded < ZERO` —
/// false for a negative zero, so the `-` came through the `{:.2}` instead.
fn fmt_usd(d: rust_decimal::Decimal) -> String {
    let rounded = d.round_dp(2);
    if rounded < rust_decimal::Decimal::ZERO {
        format!("-${:.2}", rounded.abs())
    } else {
        format!("${:.2}", rounded)
    }
}

#[test]
fn a_money_2_zero_income_month_is_not_a_negative_zero() {
    let (_d, store) = negative_zero_fixture();
    let nums = store.five_numbers(2026, 1).unwrap();
    assert!(!nums.total_income.is_sign_negative(), "income must not carry a sign flag");
    assert_eq!(nums.total_income.to_string(), "0", "CLI text and --json read this");
    assert_eq!(fmt_usd(nums.total_income), "$0.00", "TUI dashboard");
    // The figures derived from it were already right and must stay right.
    assert_eq!(nums.total_expenses, dec!(100.00));
    assert_eq!(nums.net_cash_flow, dec!(-100.00));
    assert_eq!(nums.savings_rate, dec!(0));
}

#[test]
fn a_money_2_zero_income_year_is_not_a_negative_zero() {
    let (_d, store) = negative_zero_fixture();
    let nums = store.five_numbers_year(2026).unwrap();
    assert!(!nums.total_income.is_sign_negative());
    assert_eq!(nums.total_income.to_string(), "0");
}

#[test]
fn a_money_2_zero_tithing_base_is_not_a_negative_zero() {
    let (_d, store) = negative_zero_fixture();
    let t = store.tithing_status(2026).unwrap();
    assert!(!t.base.is_sign_negative(), "the giving report's Base must not carry a sign flag");
    assert_eq!(t.base.to_string(), "0");
    assert_eq!(fmt_usd(t.base), "$0.00");
    // Verified rather than assumed: `owed = (base * rate).round_dp(2)` over a
    // normalised zero base keeps no sign flag either.
    assert!(!t.owed.is_sign_negative(), "owed is derived from base");
    assert_eq!(t.owed.to_string(), "0");
    assert_eq!(fmt_usd(t.owed), "$0.00");
    assert!(!t.balance.is_sign_negative(), "balance = owed - paid");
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

/// A tithing test ledger: a paycheck in `income_account`, a $50 payment to
/// `paid_account`, under the given `[tithing]` body.
fn tithing_store(tithing_toml: &str, income_account: &str, paid_account: &str) -> (tempfile::TempDir, GleanStore) {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("glean.toml"), format!(r#"
[tithing]
{tithing_toml}

[sync]
journal_dir = "."
cache_path = ":memory:"
"#)).unwrap();
    std::fs::write(dir.path().join("march.journal"), format!("
2026-03-01 * PAYROLL DIRECT DEPOSIT
    ; glean-id: cccccccc-cccc-4ccc-cccc-cccccccccccc
    assets:checking:chase      $5000.00
    {income_account}      -$5000.00

2026-03-15 * Church
    ; glean-id: dddddddd-dddd-4ddd-dddd-dddddddddddd
    {paid_account}     $50.00
    assets:checking:chase      -$50.00
")).unwrap();
    let store = GleanStore::from_dir(dir.path()).unwrap();
    (dir, store)
}

#[test]
fn tithing_paid_accounts_default_to_giving_tithing() {
    // A config written before `paid_accounts` existed behaves as it always did.
    let (_d, store) = tithing_store(
        "base_accounts = [\"income:salary\"]\nexclude_accounts = []\nrate = 0.10",
        "income:salary", "expenses:giving:tithing",
    );
    let t = store.tithing_status(2026).unwrap();
    assert_eq!(t.paid, dec!(50.00));
    assert_eq!(t.paid_accounts, vec!["expenses:giving:tithing".to_string()]);
}

#[test]
fn tithing_paid_accounts_are_configurable() {
    // The Paid side used to be hard-coded; a household that books tithing to
    // its own account saw Paid 0 forever.
    let (_d, store) = tithing_store(
        "base_accounts = [\"income:salary\"]\nexclude_accounts = []\nrate = 0.10\npaid_accounts = [\"expenses:church\"]",
        "income:salary", "expenses:church",
    );
    let t = store.tithing_status(2026).unwrap();
    assert_eq!(t.paid, dec!(50.00));
    assert_eq!(t.balance, dec!(450.00));
    assert_eq!(t.paid_accounts, vec!["expenses:church".to_string()]);
}

#[test]
fn tithing_rate_zero_is_off_not_paid() {
    let (_d, store) = tithing_store(
        "base_accounts = [\"income:salary\"]\nexclude_accounts = []\nrate = 0.0",
        "income:salary", "expenses:giving:tithing",
    );
    let t = store.tithing_status(2026).unwrap();
    assert!(t.off, "rate 0 means the household does not track tithing");
    assert!(!t.no_base_income);
}

#[test]
fn tithing_no_base_income_names_where_income_landed() {
    let (_d, store) = tithing_store(
        "base_accounts = [\"income:salary\"]\nexclude_accounts = []\nrate = 0.10",
        "income:uncategorized", "expenses:giving:tithing",
    );
    let t = store.tithing_status(2026).unwrap();
    assert!(t.no_base_income);
    assert!(!t.off);
    assert_eq!(t.income_elsewhere.len(), 1);
    assert_eq!(t.income_elsewhere[0].account, "income:uncategorized");
    assert_eq!(t.income_elsewhere[0].amount, dec!(5000.00));
}

#[test]
fn tithing_base_excluded_below_zero_keeps_its_gross() {
    // The status carries the base before exclusions and what they took, so a
    // base that exclusions push to zero or below (a January tax payment larger
    // than the first paycheck) can be told apart from "no income" — the CLI
    // test `tithing_base_excluded_below_zero_says_so_not_no_income` drives it.
    let (_d, store) = tithing_store(
        "base_accounts = [\"income:salary\"]\nexclude_accounts = [\"expenses:giving:tithing\"]\nrate = 0.10",
        "income:salary", "expenses:giving:tithing",
    );
    let t = store.tithing_status(2026).unwrap();
    assert_eq!(t.gross_base, dec!(5000.00));
    assert_eq!(t.excluded, dec!(50.00));
    assert_eq!(t.base, dec!(4950.00));
}
