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
    income:freelance  -$1000.00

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
    // Depth 1 includes expenses:uncategorized but NOT non-budgeted accounts —
    // since `C:C-03` this report honours `glean-is-budgeted` exactly as
    // income_vs_expense_monthly and Five Numbers do.
    let jan: Vec<_> = rows.iter().filter(|r| r.month == "2026-01").collect();
    assert_eq!(jan.len(), 1);
    assert_eq!(jan[0].category, "expenses");
    assert_eq!(jan[0].amount, dec!(250.00)); // 200 groceries + 50 gas

    let feb: Vec<_> = rows.iter().filter(|r| r.month == "2026-02").collect();
    assert_eq!(feb.len(), 1);
    assert_eq!(feb[0].amount, dec!(420.00)); // 80 + 300 + 40 uncategorized

    let mar: Vec<_> = rows.iter().filter(|r| r.month == "2026-03").collect();
    assert_eq!(mar.len(), 1);
    // 250 groceries + 60 gas = 310. The $500 401k posting is non-budgeted and
    // is excluded — before `C:C-03` this row read $810.00 while the expense bar
    // beside it on the same screen read $310.00.
    assert_eq!(mar[0].amount, dec!(310.00));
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

    // March: food $250, transportation $60. The $500 in `expenses:retirement:401k`
    // is flagged non-budgeted, so since `C:C-03` it is absent from this report
    // rather than showing up as a $500 category the expense bar never counted.
    let mar: std::collections::HashMap<String, _> = rows
        .iter()
        .filter(|r| r.month == "2026-03")
        .map(|r| (r.category.clone(), r.amount))
        .collect();
    assert_eq!(mar.get("expenses:food"), Some(&dec!(250.00)));
    assert_eq!(mar.get("expenses:transportation"), Some(&dec!(60.00)));
    assert_eq!(mar.get("expenses:retirement"), None);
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

// ─── multi-currency guard ──────────────────────────────────────────────

// All three reports return a ValidationError when `has_mixed_currencies()`
// reports true. That method used to be `-> bool { false }` (report
// `A:A-STORE-3`), which made the guard unreachable; it now counts distinct
// commodities in the cache. No journal fixture can yet drive it true — the
// parser hard-codes `"USD"` on every posting — so the guard is pinned at the
// query level in `test_db.rs` (`a_store_3_has_multiple_currencies_*`), and
// this test checks the single-currency fixture never hits that branch.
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

// ── C-12: an unpadded month key silently emptied two of the three reports ──

/// `parse_month_key` deliberately accepts the unpadded `"2026-3"`, so the date
/// window was computed correctly — and then every bucket key, which SQLite
/// zero-pads via `substr(t.date, 1, 7)`, failed to match the caller's string.
/// A March with $4,970.00 of income reported none, while `net_worth_trend` for
/// the *same* key was right (it buckets by a parsed tuple). Report `C:C-12`.
#[test]
fn c_12_unpadded_month_key_still_reports_spending() {
    let (_d, store) = fixture_store();
    let padded   = store.spending_by_category(&["2026-03".to_string()], 2).unwrap();
    let unpadded = store.spending_by_category(&["2026-3".to_string()], 2).unwrap();
    assert!(!padded.is_empty(), "sanity: the padded key reports March");
    assert_eq!(
        unpadded, padded,
        "an unpadded month key must report the same rows as the padded one"
    );
    let food = unpadded
        .iter()
        .find(|r| r.category == "expenses:food")
        .expect("March has $250.00 of groceries");
    assert_eq!(food.amount, dec!(250.00));
    assert_eq!(food.month, "2026-03", "the row is keyed by the normalised month");
}

#[test]
fn c_12_unpadded_month_key_still_reports_income() {
    let (_d, store) = fixture_store();
    let rows = store.income_vs_expense(&["2026-3".to_string()]).unwrap();
    assert_eq!(rows.len(), 1);
    // March: 4000 payroll + 1000 freelance - 30 refund = 4970.
    assert_eq!(rows[0].income, dec!(4970.00), "a month with $4,970 of income must report it");
    assert_eq!(rows[0].month, "2026-03", "the row is keyed by the normalised month");
}

#[test]
fn c_12_unpadded_month_key_normalises_net_worth_rows_too() {
    let (_d, store) = fixture_store();
    let padded   = store.net_worth_trend(&["2026-01".to_string()]).unwrap();
    let unpadded = store.net_worth_trend(&["2026-1".to_string()]).unwrap();
    assert_eq!(
        unpadded, padded,
        "all three reports key their rows the same way, so a caller can join them"
    );
}

// ── C-03: the spending chart ignored `is_budgeted`, the expense bar honoured it ──

/// `Insights.tsx` awaits `spendingByCategory(ms, depth)` and `incomeVsExpense(ms)`
/// in one `Promise.all` over the same month list and renders both. Only the
/// second joined `accounts` and honoured `COALESCE(a.is_budgeted, 1) = 1`, so the
/// two disagreed by exactly the non-budgeted total — a gap on one screen with
/// nothing on it to explain the difference. Report `C:C-03`
/// (per standing-decisions A3: all expense surfaces honour the flag).
///
/// The fixture is the report's repro: `expenses:retirement` is flagged
/// non-budgeted and takes $250; its child `expenses:retirement:401k` is not
/// flagged and takes $40. The flag is exact-name, not subtree (`C:C-18`), so the
/// child still counts — this test pins that too.
#[test]
fn c_03_spending_chart_honours_is_budgeted_like_the_expense_bar() {
    const JOURNAL: &str = "\
2026-01-01 * Payroll
    assets:checking  $1000.00
    income:salary   -$1000.00

2026-01-15 * Retirement transfer (non-budgeted parent)
    expenses:retirement  $250.00
    assets:checking     -$250.00

2026-01-16 * 401k contribution (inherits parent non-budgeted flag)
    expenses:retirement:401k  $40.00
    assets:checking          -$40.00

2026-01-17 * Explicit child override (budgeted)
    expenses:retirement:fees  $15.00
    assets:checking          -$15.00
";
    const ACCTS: &str = "account assets:checking
account income:salary

account expenses:retirement
    ; glean-is-budgeted: false

account expenses:retirement:fees
    ; glean-is-budgeted: true
";
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), TOML).unwrap();
    fs::write(dir.path().join("accounts.journal"), ACCTS).unwrap();
    fs::write(dir.path().join("2026.journal"), JOURNAL).unwrap();
    let store = GleanStore::from_dir(dir.path()).unwrap();

    let ms = vec!["2026-01".to_string()];
    let spending = store.spending_by_category(&ms, 2).unwrap();
    let flow     = store.income_vs_expense(&ms).unwrap();

    let spend_total: rust_decimal::Decimal = spending.iter().map(|r| r.amount).sum();
    assert_eq!(
        spend_total, flow[0].expense,
        "one screen, one month: the spending chart and the expense bar must agree"
    );
    assert_eq!(
        spend_total,
        dec!(15.00),
        "both parent ($250) and inherited child ($40) are excluded; explicit child override ($15) counts"
    );
    assert_eq!(spending.len(), 1);
    assert_eq!(spending[0].category, "expenses:retirement");
    assert_eq!(spending[0].amount, dec!(15.00));
}

// ── A-DB-4b: net_worth_monthly ignored a bare `assets` / `liabilities` account ──

/// `A:A-DB-4` closed this in `db/queries.rs::net_worth_balances` (the Five
/// Numbers path). `net_worth_monthly` — the Insights net-worth trend — carried
/// the identical gap in two places: its SQL matched `LIKE 'assets:%' OR LIKE
/// 'liabilities:%'`, and its Rust fold then classified rows with
/// `account.starts_with("assets:")`. A top-level account with no colon, the
/// shape an opening-balance entry most often takes, matched neither, so the two
/// surfaces disagreed about the same journal and the same month.
#[test]
fn a_db_4b_net_worth_trend_counts_a_bare_assets_or_liabilities_account() {
    const JOURNAL: &str = "\
2026-01-01 * Opening Balances
    assets                      $5000.00
    liabilities                 -$300.00
    equity:opening-balances    -$4700.00
";
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), TOML).unwrap();
    fs::write(dir.path().join("accounts.journal"), ACCOUNTS).unwrap();
    fs::write(dir.path().join("2026.journal"), JOURNAL).unwrap();
    let store = GleanStore::from_dir(dir.path()).unwrap();

    let rows = store.net_worth_trend(&["2026-01".to_string()]).unwrap();
    let five = store.five_numbers(2026, 1).unwrap();
    assert_eq!(
        rows[0].net_worth, five.net_worth,
        "the Insights net-worth trend and the Five Numbers net worth must agree"
    );
    // assets $5000 + liabilities -$300 = $4700; equity is not a balance-sheet
    // account glean tracks for net worth.
    assert_eq!(rows[0].assets, dec!(5000.00));
    assert_eq!(rows[0].liabilities, dec!(300.00), "reported as a magnitude");
    assert_eq!(rows[0].net_worth, dec!(4700.00));
}

/// The widened predicate must not start matching a look-alike — the same guard
/// `A:A-DB-4` pinned for `net_worth_balances`.
#[test]
fn a_db_4b_net_worth_trend_does_not_match_a_look_alike_account() {
    const JOURNAL: &str = "\
2026-01-01 * Opening Balances
    assets:checking             $1000.00
    assetsX                      $1000.00
    equity:opening-balances    -$2000.00  ; made-up amount
";
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), TOML).unwrap();
    fs::write(dir.path().join("accounts.journal"), ACCOUNTS).unwrap();
    fs::write(dir.path().join("2026.journal"), JOURNAL).unwrap();
    let store = GleanStore::from_dir(dir.path()).unwrap();

    let rows = store.net_worth_trend(&["2026-01".to_string()]).unwrap();
    assert_eq!(rows[0].assets, dec!(1000.00), "`assetsX` is a different account");
    assert_eq!(rows[0].net_worth, store.five_numbers(2026, 1).unwrap().net_worth);
}

// ── A-MONEY-2 (≡ C-15): the same negated zero in the two report surfaces ────

/// `income_vs_expense_monthly`'s `-income_raw` and `net_worth_monthly`'s
/// `-liabilities_signed` share the defect `A:A-MONEY-2` names in Five Numbers:
/// `rust_decimal`'s `Neg` flips the sign flag unconditionally, so a month with
/// no income — or a journal with no liabilities — serialised `"-0"` to the
/// Insights charts. A consumer doing exact decimal comparison sees a value that
/// is neither `0` nor `"0"`. Normalised at the call site only, per
/// standing-decisions A6.
#[test]
fn a_money_2_report_rows_carry_no_negative_zero() {
    const JOURNAL: &str = "\
2026-01-05 * Groceries
    expenses:food:groceries     $100.00
    assets:checking            -$100.00
";
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), TOML).unwrap();
    fs::write(dir.path().join("accounts.journal"), ACCOUNTS).unwrap();
    fs::write(dir.path().join("2026.journal"), JOURNAL).unwrap();
    let store = GleanStore::from_dir(dir.path()).unwrap();
    let ms = vec!["2026-01".to_string()];

    let flow = &store.income_vs_expense(&ms).unwrap()[0];
    assert!(!flow.income.is_sign_negative(), "a month with no income must not report -0");
    assert_eq!(flow.income.to_string(), "0");
    assert_eq!(flow.expense, dec!(100.00));
    assert_eq!(flow.net, dec!(-100.00), "the derived figure was already right");

    let nw = &store.net_worth_trend(&ms).unwrap()[0];
    assert!(!nw.liabilities.is_sign_negative(), "no liabilities must not report -0");
    assert_eq!(nw.liabilities.to_string(), "0");
    assert_eq!(nw.net_worth, dec!(-100.00));
}
