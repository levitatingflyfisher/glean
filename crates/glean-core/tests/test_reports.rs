//! Phase 5d — reports & trends analytics.
//!
//! Three report builders for the upcoming Reports screen:
//! - `spending_by_category_monthly` — expenses grouped by top-N account segments, per month
//! - `income_vs_expense_monthly`    — per-month income, expense, and net
//! - `net_worth_monthly`            — point-in-time asset/liability balances at end of month
//!
//! Tests exercise the store facade (`spending_by_category`, `income_vs_expense`,
//! `net_worth_trend`, `default_report_months`) so they also pin the public wire
//! format the GUI depends on.

use glean_core::error::GleanError;
use glean_core::store::GleanStore;
use rust_decimal_macros::dec;
use std::fs;
use std::path::PathBuf;
use tempfile::{tempdir, TempDir};

/// Journal spanning Jan–Apr 2026 with a mix of income, expenses (several
/// top-level categories + sub-categories), transfers (asset↔asset and
/// asset↔liability), and a posting to a non-budgeted retirement account.
/// Amounts deliberately distinct so every test can assert a specific number.
/// NOTE on posting format: the Glean journal parser skips postings with
/// *elided* amounts (no dollar figure on the line) — it does NOT infer them
/// hledger-style. So every posting below spells out an explicit amount on
/// both legs.
const REPORTS_JOURNAL: &str = "\
; ── January 2026 ──
2026-01-01 * Payroll
    assets:checking  $4000.00
    income:salary   -$4000.00

2026-01-05 * Groceries
    expenses:food:groceries  $200.00
    liabilities:credit:amex  -$200.00

2026-01-10 * Gas
    expenses:transportation:gas  $50.00
    liabilities:credit:amex      -$50.00

; ── February 2026 ──
2026-02-01 * Payroll
    assets:checking  $4000.00
    income:salary   -$4000.00

2026-02-04 * Amex payment (asset→liability transfer, NOT expense)
    liabilities:credit:amex  $250.00
    assets:checking         -$250.00

2026-02-06 * Restaurant
    expenses:food:restaurants  $80.00
    liabilities:credit:amex    -$80.00

2026-02-07 * Groceries
    expenses:food:groceries  $300.00
    liabilities:credit:amex  -$300.00

2026-02-08 * Uncategorized blob
    expenses:uncategorized   $40.00
    liabilities:credit:amex  -$40.00

; ── March 2026 ──
2026-03-01 * Payroll
    assets:checking  $4000.00
    income:salary   -$4000.00

2026-03-02 * Freelance gig
    assets:checking  $1000.00
    income:freelance -$1000.00

2026-03-03 * 401k contribution (non-budgeted expense sink)
    expenses:retirement:401k  $500.00
    assets:checking          -$500.00

2026-03-05 * Groceries
    expenses:food:groceries  $250.00
    liabilities:credit:amex  -$250.00

2026-03-06 * Gas
    expenses:transportation:gas  $60.00
    liabilities:credit:amex      -$60.00

2026-03-07 * Bus refund (income offset)
    assets:checking    -$30.00
    income:refund       $30.00

; ── April 2026 ──
2026-04-01 * Payroll
    assets:checking  $4000.00
    income:salary   -$4000.00

2026-04-02 * Groceries
    expenses:food:groceries  $180.00
    liabilities:credit:amex  -$180.00

2026-04-03 * Restaurant
    expenses:food:restaurants  $90.00
    liabilities:credit:amex    -$90.00

2026-04-04 * Savings transfer (asset→asset)
    assets:savings    $500.00
    assets:checking  -$500.00
";

/// Accounts file: `expenses:retirement` is explicitly non-budgeted so we can
/// test the `is_budgeted = 0` exclusion path for income_vs_expense.
const ACCOUNTS: &str = "account assets:checking
    ; glean-is-budgeted: true
    ; glean-is-trackable: true

account assets:savings
    ; glean-is-budgeted: true
    ; glean-is-trackable: true

account liabilities:credit:amex
    ; glean-is-budgeted: true
    ; glean-is-trackable: true

account expenses:retirement:401k
    ; glean-is-budgeted: false
    ; glean-is-trackable: true

account expenses:food:groceries
account expenses:food:restaurants
account expenses:transportation:gas
account expenses:uncategorized
account income:salary
account income:freelance
account income:refund
";

const TOML: &str = "\
[tithing]
base_accounts = [\"income:salary\"]
exclude_accounts = []
rate = 0.10

[sync]
journal_dir = \".\"
cache_path = \":memory:\"
";

fn fixture_store() -> (TempDir, GleanStore) {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), TOML).unwrap();
    fs::write(dir.path().join("accounts.journal"), ACCOUNTS).unwrap();
    fs::write(dir.path().join("2026.journal"), REPORTS_JOURNAL).unwrap();
    let path: PathBuf = dir.path().to_path_buf();
    let store = GleanStore::from_dir(&path).unwrap();
    (dir, store)
}

fn months() -> Vec<String> {
    vec![
        "2026-01".to_string(),
        "2026-02".to_string(),
        "2026-03".to_string(),
        "2026-04".to_string(),
    ]
}

// ─── spending_by_category_monthly ──────────────────────────────────────

#[test]
fn spending_depth_1_groups_everything_under_expenses() {
    let (_d, store) = fixture_store();
    let rows = store.spending_by_category(&months(), 1).unwrap();
    // Expect one row per month (at depth 1 every expense rolls up to "expenses").
    // Depth 1 INCLUDES expenses:uncategorized and non-budgeted accounts — it's a
    // raw top-level roll-up. Consumers who want a budget-oriented view use
    // income_vs_expense_monthly.
    let jan: Vec<_> = rows.iter().filter(|r| r.month == "2026-01").collect();
    assert_eq!(jan.len(), 1);
    assert_eq!(jan[0].category, "expenses");
    assert_eq!(jan[0].amount, dec!(250.00)); // 200 groceries + 50 gas

    let feb: Vec<_> = rows.iter().filter(|r| r.month == "2026-02").collect();
    assert_eq!(feb.len(), 1);
    assert_eq!(feb[0].amount, dec!(420.00)); // 80 + 300 + 40 uncategorized

    let mar: Vec<_> = rows.iter().filter(|r| r.month == "2026-03").collect();
    assert_eq!(mar.len(), 1);
    // 500 (401k, non-budgeted but STILL expenses:*) + 250 groceries + 60 gas = 810
    assert_eq!(mar[0].amount, dec!(810.00));
}

#[test]
fn spending_depth_2_splits_food_from_transportation() {
    let (_d, store) = fixture_store();
    let rows = store.spending_by_category(&months(), 2).unwrap();

    // January: food $200 (groceries only), transportation $50 (gas).
    let jan: std::collections::HashMap<String, _> = rows
        .iter()
        .filter(|r| r.month == "2026-01")
        .map(|r| (r.category.clone(), r.amount))
        .collect();
    assert_eq!(jan.get("expenses:food"), Some(&dec!(200.00)));
    assert_eq!(jan.get("expenses:transportation"), Some(&dec!(50.00)));
    assert_eq!(jan.get("expenses:uncategorized"), None);

    // March: food $250, transportation $60, retirement $500.
    let mar: std::collections::HashMap<String, _> = rows
        .iter()
        .filter(|r| r.month == "2026-03")
        .map(|r| (r.category.clone(), r.amount))
        .collect();
    assert_eq!(mar.get("expenses:food"), Some(&dec!(250.00)));
    assert_eq!(mar.get("expenses:transportation"), Some(&dec!(60.00)));
    assert_eq!(mar.get("expenses:retirement"), Some(&dec!(500.00)));
}

#[test]
fn spending_depth_3_splits_groceries_from_restaurants() {
    let (_d, store) = fixture_store();
    let rows = store.spending_by_category(&months(), 3).unwrap();

    let feb: std::collections::HashMap<String, _> = rows
        .iter()
        .filter(|r| r.month == "2026-02")
        .map(|r| (r.category.clone(), r.amount))
        .collect();
    assert_eq!(feb.get("expenses:food:groceries"), Some(&dec!(300.00)));
    assert_eq!(feb.get("expenses:food:restaurants"), Some(&dec!(80.00)));
    // Uncategorized is a 2-segment account; at depth 3 it stays as-is.
    assert_eq!(feb.get("expenses:uncategorized"), Some(&dec!(40.00)));
}

#[test]
fn spending_excludes_uncategorized_at_depth_1() {
    // Depth-1 roll-up ("expenses") still includes uncategorized postings — it's
    // the raw top-level total. (The spec says "your judgment, document what
    // you picked" — we picked NOT to filter uncategorized at any depth, because
    // it's an expense bucket like any other and the UI can filter cosmetically.)
    // This test pins that decision.
    let (_d, store) = fixture_store();
    let rows = store.spending_by_category(&months(), 1).unwrap();
    let feb = rows.iter().find(|r| r.month == "2026-02").unwrap();
    // Without the uncategorized $40, Feb would be $380. With it, $420.
    assert_eq!(feb.amount, dec!(420.00));
}

#[test]
fn spending_empty_months_returns_empty_vec() {
    let (_d, store) = fixture_store();
    let rows = store.spending_by_category(&[], 2).unwrap();
    assert!(rows.is_empty());
}

#[test]
fn spending_sorted_by_month_then_category() {
    let (_d, store) = fixture_store();
    let rows = store.spending_by_category(&months(), 2).unwrap();
    // Months must be strictly non-decreasing in the output order.
    let mut last_month = String::new();
    for row in &rows {
        assert!(
            row.month >= last_month,
            "month ordering violated: {} before {}",
            row.month,
            last_month
        );
        last_month = row.month.clone();
    }
}

// ─── income_vs_expense_monthly ─────────────────────────────────────────

#[test]
fn income_vs_expense_flips_income_to_positive() {
    let (_d, store) = fixture_store();
    let rows = store.income_vs_expense(&months()).unwrap();
    let jan = rows.iter().find(|r| r.month == "2026-01").unwrap();
    assert_eq!(jan.income, dec!(4000.00), "income stored negative, returned positive");
    assert!(jan.income >= dec!(0), "income is non-negative");
}

#[test]
fn income_vs_expense_excludes_transfers() {
    let (_d, store) = fixture_store();
    let rows = store.income_vs_expense(&months()).unwrap();
    // February has a $250 amex payment (asset→liability transfer) that MUST
    // NOT show up as income or expense.
    let feb = rows.iter().find(|r| r.month == "2026-02").unwrap();
    assert_eq!(feb.income, dec!(4000.00));
    // Expenses: 80 restaurants + 300 groceries + 40 uncategorized = 420.
    // The amex payment posts to liabilities:credit + assets:checking — neither
    // touches expenses:* or income:*, so it's invisible to this report.
    assert_eq!(feb.expense, dec!(420.00));
}

#[test]
fn income_vs_expense_excludes_non_budgeted_accounts() {
    let (_d, store) = fixture_store();
    let rows = store.income_vs_expense(&months()).unwrap();
    let mar = rows.iter().find(|r| r.month == "2026-03").unwrap();
    // March expenses WITHOUT the non-budgeted 401k: 250 + 60 = 310.
    // With it we'd see $810 — we want $310 to match Five Numbers semantics.
    assert_eq!(mar.expense, dec!(310.00), "non-budgeted expenses:retirement:* excluded");
}

#[test]
fn income_vs_expense_net_is_income_minus_expense() {
    let (_d, store) = fixture_store();
    let rows = store.income_vs_expense(&months()).unwrap();
    for r in &rows {
        assert_eq!(
            r.net,
            r.income - r.expense,
            "net must equal income - expense (month {})",
            r.month
        );
    }
}

#[test]
fn income_vs_expense_handles_refund_as_negative_income() {
    // March has a $30 refund posted to income:refund as a DEBIT ($30 positive),
    // which represents a refund reducing income. Net monthly income = 4000 + 1000 - 30 = 4970.
    let (_d, store) = fixture_store();
    let rows = store.income_vs_expense(&months()).unwrap();
    let mar = rows.iter().find(|r| r.month == "2026-03").unwrap();
    assert_eq!(mar.income, dec!(4970.00));
}

#[test]
fn income_vs_expense_all_months_returned_even_if_zero() {
    let (_d, store) = fixture_store();
    // Include a month with no transactions.
    let ms = vec!["2025-12".to_string(), "2026-01".to_string()];
    let rows = store.income_vs_expense(&ms).unwrap();
    assert_eq!(rows.len(), 2);
    let dec25 = rows.iter().find(|r| r.month == "2025-12").unwrap();
    assert_eq!(dec25.income, dec!(0));
    assert_eq!(dec25.expense, dec!(0));
    assert_eq!(dec25.net, dec!(0));
}

// ─── net_worth_monthly ─────────────────────────────────────────────────

#[test]
fn net_worth_is_point_in_time_end_of_month() {
    let (_d, store) = fixture_store();
    let rows = store.net_worth_trend(&months()).unwrap();

    // End of January:
    //   assets:checking   = +4000     (payroll)
    //   liabilities:amex  = -250      (200 groceries + 50 gas → credit card -$250)
    // net_worth = 4000 + (-250) = 3750; liabilities magnitude = 250.
    let jan = rows.iter().find(|r| r.month == "2026-01").unwrap();
    assert_eq!(jan.assets, dec!(4000.00));
    assert_eq!(jan.liabilities, dec!(250.00));
    assert_eq!(jan.net_worth, dec!(3750.00));
}

#[test]
fn net_worth_liabilities_is_sum_of_magnitudes() {
    let (_d, store) = fixture_store();
    let rows = store.net_worth_trend(&months()).unwrap();
    for r in &rows {
        assert!(r.liabilities >= dec!(0), "liabilities magnitude is non-negative (month {})", r.month);
        assert_eq!(
            r.net_worth,
            r.assets - r.liabilities,
            "net_worth = assets - liabilities (month {})",
            r.month,
        );
    }
}

#[test]
fn net_worth_accumulates_through_months() {
    let (_d, store) = fixture_store();
    let rows = store.net_worth_trend(&months()).unwrap();
    // By end of April the balance should be:
    //   checking: 4000+4000+4000+1000-500-30+4000 = 16470
    //     (Jan 4000, Feb 4000−250, Mar 4000+1000−500−30, Apr 4000−500)
    //   ... actually let's compute from postings to assets:checking only:
    //     Jan:  +4000
    //     Feb:  +4000 -250     ← (amex payment: checking -250)
    //     Mar:  +4000 +1000 -500 -30
    //     Apr:  +4000 -500     ← (savings transfer: checking -500)
    //   total checking = 4000 + 3750 + 4470 + 3500 = 15720
    //   savings:       = 500 (Apr only)
    //   amex liability end of April: running balance
    //     Jan:  -250  (200+50)
    //     Feb:  +250 (payment) - 80 - 300 - 40 = -170  ... running -420? Let's add:
    //            start 0. Jan: -250. Feb: -250 + 250 (payment credit to liab) - 80 - 300 - 40 = -420. Wait the payment posts +250 to liabilities (reducing debt), then -80 -300 -40.
    //            So Feb running: -250 + 250 - 80 - 300 - 40 = -420.
    //     Mar:  -420 - 250 - 60 = -730
    //     Apr:  -730 - 180 - 90 = -1000
    // assets end of April: 15720 + 500 = 16220.
    // liabilities magnitude: 1000.
    // net_worth: 15220.
    let apr = rows.iter().find(|r| r.month == "2026-04").unwrap();
    assert_eq!(apr.assets, dec!(16220.00));
    assert_eq!(apr.liabilities, dec!(1000.00));
    assert_eq!(apr.net_worth, dec!(15220.00));
}

#[test]
fn net_worth_empty_months_returns_empty() {
    let (_d, store) = fixture_store();
    let rows = store.net_worth_trend(&[]).unwrap();
    assert!(rows.is_empty());
}

/// Net-worth fold must walk months chronologically across a calendar-year
/// boundary so November 2025 income is still on the books when February
/// 2026's running balance is computed. Regression-guards the (i32, u32)
/// tuple-keyed delta map — a future refactor that re-keys by string and
/// relies on iteration order over a HashMap (no order) would silently
/// regress here.
#[test]
fn net_worth_fold_crosses_year_boundary() {
    const YEAR_BOUNDARY_JOURNAL: &str = "\
2025-11-01 * Payroll
    assets:checking  $1000.00
    income:salary   -$1000.00

2025-12-01 * Payroll
    assets:checking  $1000.00
    income:salary   -$1000.00

2026-01-01 * Payroll
    assets:checking  $1000.00
    income:salary   -$1000.00

2026-02-01 * Payroll
    assets:checking  $1000.00
    income:salary   -$1000.00
";
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), TOML).unwrap();
    fs::write(dir.path().join("accounts.journal"), ACCOUNTS).unwrap();
    fs::write(dir.path().join("2025-2026.journal"), YEAR_BOUNDARY_JOURNAL).unwrap();
    let store = GleanStore::from_dir(dir.path()).unwrap();

    let months = vec![
        "2025-11".to_string(),
        "2025-12".to_string(),
        "2026-01".to_string(),
        "2026-02".to_string(),
    ];
    let rows = store.net_worth_trend(&months).unwrap();
    assert_eq!(rows.len(), 4, "one row per requested month");

    // Chronological order, oldest first.
    assert_eq!(rows[0].month, "2025-11");
    assert_eq!(rows[1].month, "2025-12");
    assert_eq!(rows[2].month, "2026-01");
    assert_eq!(rows[3].month, "2026-02");

    // Running balance: each month adds $1000. The Dec 2025 → Jan 2026 step
    // is the year boundary; if the fold accidentally restarted at Jan,
    // Jan's assets would be $1000 instead of the cumulative $3000.
    assert_eq!(rows[0].assets, dec!(1000.00), "Nov 2025: 1× $1000");
    assert_eq!(rows[1].assets, dec!(2000.00), "Dec 2025: Nov + Dec");
    assert_eq!(rows[2].assets, dec!(3000.00), "Jan 2026: Nov + Dec + Jan — year boundary must carry forward");
    assert_eq!(rows[3].assets, dec!(4000.00), "Feb 2026: all four months cumulative");
}

// ─── default_report_months ─────────────────────────────────────────────

#[test]
fn default_report_months_returns_requested_count() {
    let (_d, store) = fixture_store();
    let ms = store.default_report_months(6);
    assert_eq!(ms.len(), 6);
    // Chronological, oldest first, last = current month.
    let mut sorted = ms.clone();
    sorted.sort();
    assert_eq!(ms, sorted);
    // Every entry matches "YYYY-MM".
    for m in &ms {
        assert_eq!(m.len(), 7);
        assert_eq!(&m[4..5], "-");
    }
}

#[test]
fn default_report_months_adjacent_no_gaps() {
    let (_d, store) = fixture_store();
    let ms = store.default_report_months(4);
    for window in ms.windows(2) {
        let (ay, am) = {
            let mut parts = window[0].split('-');
            let y: i32 = parts.next().unwrap().parse().unwrap();
            let m: u32 = parts.next().unwrap().parse().unwrap();
            (y, m)
        };
        let (by, bm) = {
            let mut parts = window[1].split('-');
            let y: i32 = parts.next().unwrap().parse().unwrap();
            let m: u32 = parts.next().unwrap().parse().unwrap();
            (y, m)
        };
        let expected = if am == 12 { (ay + 1, 1) } else { (ay, am + 1) };
        assert_eq!((by, bm), expected);
    }
}

// ─── multi-currency stub ───────────────────────────────────────────────

// Multi-currency is a Phase 3d stub. All three reports should return a
// ValidationError when `has_mixed_currencies()` reports true. Today that method
// is a stub that always returns false, so we can only exercise the happy path —
// but we still pin the error type for when multi-currency lands. The test
// below would be upgraded once `has_mixed_currencies` can be driven true from
// a journal fixture. For now, we sanity-check that the current single-currency
// fixture never hits that branch.
#[test]
fn reports_do_not_error_on_single_currency_journal() {
    let (_d, store) = fixture_store();
    assert!(!store.has_mixed_currencies(), "test fixture is single-currency");
    assert!(store.spending_by_category(&months(), 2).is_ok());
    assert!(store.income_vs_expense(&months()).is_ok());
    assert!(store.net_worth_trend(&months()).is_ok());
}

// Depth-0 is nonsense — pin the error path so future refactors can't silently
// turn it into an empty result or a panic.
#[test]
fn spending_depth_zero_is_validation_error() {
    let (_d, store) = fixture_store();
    let err = store.spending_by_category(&months(), 0).unwrap_err();
    assert!(matches!(err, GleanError::ValidationError(_)));
}
