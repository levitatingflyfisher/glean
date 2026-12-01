//! Spending pace — this month's cumulative spend against the median (and the
//! middle half) of the previous months to the same day. Powers the Dashboard's
//! pace line (docs/design/design-notes.md D6).
//!
//! Every expected figure below is worked by hand from the journal, so the
//! tests pin the arithmetic, not just the shape.

use chrono::NaiveDate;
use glean_core::error::GleanError;
use glean_core::scope::Scope;
use glean_core::store::GleanStore;
use rust_decimal::Decimal;
use rust_decimal_macros::dec;
use std::fs;
use tempfile::{tempdir, TempDir};

/// Six history months before July 2026. March has income but no spending, so
/// it has no records to call typical; May carries a non-budgeted 401k posting
/// (never spending) and the one `trip:x` transaction.
const JOURNAL: &str = "\
2026-01-01 * Rent
    expenses:housing  $1000.00
    assets:checking  -$1000.00
2026-01-10 * Food
    expenses:food  $100.00
    assets:checking  -$100.00
2026-01-20 * Food
    expenses:food  $200.00
    assets:checking  -$200.00

2026-02-01 * Rent
    expenses:housing  $1000.00
    assets:checking  -$1000.00
2026-02-05 * Food
    expenses:food  $50.00
    assets:checking  -$50.00
2026-02-28 * Food
    expenses:food  $300.00
    assets:checking  -$300.00

2026-03-01 * Payroll
    assets:checking  $4000.00
    income:salary   -$4000.00

2026-04-01 * Rent
    expenses:housing  $1000.00
    assets:checking  -$1000.00
2026-04-10 * Food
    expenses:food  $300.00
    assets:checking  -$300.00
2026-04-30 * Food
    expenses:food  $100.00
    assets:checking  -$100.00

2026-05-02 * Rent
    expenses:housing  $1000.00
    assets:checking  -$1000.00
2026-05-05 * 401k (non-budgeted, not spending)
    expenses:retirement:401k  $500.00
    assets:checking          -$500.00
2026-05-10 * Trip food
    expenses:food  $200.00  ; trip:x
    assets:checking  -$200.00  ; trip:x
2026-05-31 * Food
    expenses:food  $100.00
    assets:checking  -$100.00

2026-06-01 * Rent
    expenses:housing  $1100.00
    assets:checking  -$1100.00
2026-06-15 * Food
    expenses:food  $400.00
    assets:checking  -$400.00

2026-07-01 * Rent
    expenses:housing  $1000.00
    assets:checking  -$1000.00
2026-07-03 * Food
    expenses:food  $40.00
    assets:checking  -$40.00
2026-07-09 * Food
    expenses:food  $60.00
    assets:checking  -$60.00
2026-07-12 * Food (after today)
    expenses:food  $70.00
    assets:checking  -$70.00
";

const ACCOUNTS: &str = "account assets:checking
account expenses:housing
account expenses:food
account expenses:retirement:401k
    ; glean-is-budgeted: false
account income:salary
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

fn store() -> (TempDir, GleanStore) {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), TOML).unwrap();
    fs::write(dir.path().join("accounts.journal"), ACCOUNTS).unwrap();
    fs::write(dir.path().join("2026.journal"), JOURNAL).unwrap();
    let s = GleanStore::from_dir(dir.path()).unwrap();
    (dir, s)
}

fn d(y: i32, m: u32, day: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(y, m, day).unwrap()
}

#[test]
fn current_month_runs_through_today_cumulatively() {
    let (_d, s) = store();
    let p = s.spending_pace("2026-07", 6, &Scope::default(), d(2026, 7, 10)).unwrap();
    assert_eq!(p.month, "2026-07");
    assert_eq!(p.days_in_month, 31);
    assert_eq!(p.through_day, 10);
    assert_eq!(p.current.len(), 10);
    assert_eq!(p.current[0], dec!(1000.00));
    assert_eq!(p.current[1], dec!(1000.00));
    assert_eq!(p.current[2], dec!(1040.00));
    assert_eq!(p.current[8], dec!(1100.00));
    // The 12th is after today: not in the line.
    assert_eq!(p.current[9], dec!(1100.00));
}

#[test]
fn typical_is_median_and_quartiles_of_months_with_records() {
    let (_d, s) = store();
    let p = s.spending_pace("2026-07", 6, &Scope::default(), d(2026, 7, 10)).unwrap();
    // March had no spending records: it is left out, never counted as $0.
    assert_eq!(p.history_months, vec!["2026-01", "2026-02", "2026-04", "2026-05", "2026-06"]);
    let t = p.typical.expect("five months is enough history");
    assert_eq!(t.len(), 31);
    // Day 10: Jan 1100, Feb 1050, Apr 1300, May 1200, Jun 1100.
    assert_eq!((t[9].day, t[9].median, t[9].q1, t[9].q3), (10, dec!(1100), dec!(1100), dec!(1200)));
    // Day 31: a shorter month counts its whole total (it has ended).
    // Jan 1300, Feb 1350, Apr 1400, May 1300, Jun 1500.
    assert_eq!((t[30].median, t[30].q1, t[30].q3), (dec!(1350), dec!(1300), dec!(1400)));
}

#[test]
fn quartiles_interpolate_between_months() {
    let (_d, s) = store();
    let p = s.spending_pace("2026-07", 6, &Scope::default(), d(2026, 7, 10)).unwrap();
    let t = p.typical.unwrap();
    // Day 5: Jan 1000, Feb 1050, Apr 1000, May 1000, Jun 1100 → 1000,1000,1000,1050,1100.
    assert_eq!((t[4].median, t[4].q1, t[4].q3), (dec!(1000), dec!(1000), dec!(1050)));
    // Day 1: May's rent is on the 2nd → Jan 1000, Feb 1000, Apr 1000, May 0, Jun 1100.
    assert_eq!((t[0].median, t[0].q1, t[0].q3), (dec!(1000), dec!(1000), dec!(1000)));
}

#[test]
fn a_closed_month_ends_at_the_same_spending_as_income_vs_expense() {
    // C:C-03 class of bug: two expense surfaces must never disagree. The
    // pace line's last day is the month's expense in the cash-flow report.
    let (_d, s) = store();
    let p = s.spending_pace("2026-05", 6, &Scope::default(), d(2026, 7, 10)).unwrap();
    assert_eq!(p.through_day, 31);
    let ie = s.income_vs_expense(&["2026-05".to_string()]).unwrap();
    assert_eq!(*p.current.last().unwrap(), ie[0].expense);
    assert_eq!(ie[0].expense, dec!(1300.00)); // the 401k is not spending
}

#[test]
fn a_future_month_has_no_line_yet() {
    let (_d, s) = store();
    let p = s.spending_pace("2026-08", 6, &Scope::default(), d(2026, 7, 10)).unwrap();
    assert_eq!(p.through_day, 0);
    assert!(p.current.is_empty());
}

#[test]
fn honours_the_shared_scope_and_refuses_a_typical_from_too_few_months() {
    let (_d, s) = store();
    let p = s.spending_pace("2026-07", 6, &Scope::tag("trip:x"), d(2026, 7, 10)).unwrap();
    assert_eq!(p.history_months, vec!["2026-05"]);
    assert!(p.typical.is_none(), "one month is not a typical month");
    assert!(p.current.iter().all(|v| *v == Decimal::ZERO));
}

#[test]
fn history_window_and_month_are_validated() {
    let (_d, s) = store();
    let today = d(2026, 7, 10);
    assert!(matches!(s.spending_pace("2026-07", 0, &Scope::default(), today), Err(GleanError::ValidationError(_))));
    assert!(matches!(s.spending_pace("2026-07", 25, &Scope::default(), today), Err(GleanError::ValidationError(_))));
    assert!(matches!(s.spending_pace("2026-13", 6, &Scope::default(), today), Err(GleanError::ValidationError(_))));
}

#[test]
fn history_only_looks_back_the_months_asked() {
    let (_d, s) = store();
    let p = s.spending_pace("2026-07", 3, &Scope::default(), d(2026, 7, 10)).unwrap();
    assert_eq!(p.history_months, vec!["2026-04", "2026-05", "2026-06"]);
    let t = p.typical.unwrap();
    // Day 10: Apr 1300, May 1200, Jun 1100.
    assert_eq!((t[9].median, t[9].q1, t[9].q3), (dec!(1200), dec!(1150), dec!(1250)));
}
