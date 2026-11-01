//! 6-month envelope history tests.
//!
//! `get_envelope_history(envelope_name, months)` returns a chronological
//! list of `(month, allocated, spent)` triples for the past N months ending
//! at the current calendar month. Used by the Budget screen's per-envelope
//! sparkline.

use chrono::NaiveDate;
use glean_core::error::GleanError;
use glean_core::store::GleanStore;
use rust_decimal_macros::dec;
use std::fs;
use std::path::PathBuf;
use tempfile::{tempdir, TempDir};

/// Reference date used by tests that assert on specific months in the
/// fixture journal (which spans 2025-11 → 2026-04). Pinning `as_of` here
/// means the 6-month window deterministically lands on 2025-11..2026-04
/// regardless of the wall clock.
fn as_of() -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 4, 15).unwrap()
}

/// Multi-month journal spanning 2025-11 → 2026-04 for food + gas so we can
/// assert per-month numbers independently. Amounts chosen to be distinct
/// for every (month, account) pair.
const HISTORY_JOURNAL: &str = "\
2025-11-05 * Grocermart
    expenses:food:groceries  $100.00
    liabilities:credit:amex

2025-12-05 * Grocermart
    expenses:food:groceries  $200.00
    liabilities:credit:amex

2026-01-05 * Grocermart
    expenses:food:groceries  $150.00
    liabilities:credit:amex

2026-02-05 * Grocermart
    expenses:food:groceries  $175.00
    liabilities:credit:amex

2026-03-05 * Grocermart
    expenses:food:groceries  $300.00
    liabilities:credit:amex

2026-03-22 * Burrito Place
    expenses:food:restaurants  $50.00
    liabilities:credit:amex

2026-04-02 * Corner Grocery
    expenses:food:groceries  $200.00
    liabilities:credit:amex

2026-04-10 * Fuelco
    expenses:transportation:gas  $60.00
    liabilities:credit:amex

2026-04-12 * Sample Bistro
    expenses:food:restaurants  $120.00
    liabilities:credit:amex
";

const MINIMAL_ACCOUNTS: &str = "account assets:checking
account liabilities:credit:amex
account expenses:food:groceries
account expenses:food:restaurants
account expenses:transportation:gas
";

fn fixture_dir(toml_body: &str) -> (TempDir, PathBuf) {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), toml_body).unwrap();
    fs::write(dir.path().join("accounts.journal"), MINIMAL_ACCOUNTS).unwrap();
    fs::write(dir.path().join("history.journal"), HISTORY_JOURNAL).unwrap();
    let path = dir.path().to_path_buf();
    (dir, path)
}

fn toml_with_envelopes(body: &str) -> String {
    format!(
        "[tithing]
base_accounts = [\"income:salary\"]
exclude_accounts = []
rate = 0.10

[sync]
journal_dir = \".\"
cache_path = \":memory:\"

{body}
"
    )
}

// ── Test 1: requested number of months ──────────────────────────────────

#[test]
fn history_has_requested_number_of_months() {
    let toml = toml_with_envelopes(
        "[[envelope]]
name = \"Food\"
accounts = [\"expenses:food:groceries\", \"expenses:food:restaurants\"]
default_monthly = \"500.00\"
rollover = false
",
    );
    let (_d, path) = fixture_dir(&toml);
    let store = GleanStore::from_dir(&path).unwrap();
    let history = store.get_envelope_history("Food", 6).unwrap();
    assert_eq!(history.envelope_name, "Food");
    assert_eq!(history.points.len(), 6, "six months requested => six points");
}

// ── Test 2: chronological order, oldest first ───────────────────────────

#[test]
fn history_months_are_chronological_oldest_first() {
    let toml = toml_with_envelopes(
        "[[envelope]]
name = \"Food\"
accounts = [\"expenses:food:groceries\", \"expenses:food:restaurants\"]
default_monthly = \"500.00\"
rollover = false
",
    );
    let (_d, path) = fixture_dir(&toml);
    let store = GleanStore::from_dir(&path).unwrap();
    let history = store.get_envelope_history("Food", 6).unwrap();
    // Collect the months in order and confirm strictly ascending
    let months: Vec<String> = history.points.iter().map(|p| p.month.clone()).collect();
    let mut sorted = months.clone();
    sorted.sort();
    assert_eq!(months, sorted, "points must be chronological oldest first");
    // Check adjacency — no gaps
    for window in history.points.windows(2) {
        let a = &window[0].month;
        let b = &window[1].month;
        // Parse "YYYY-MM"
        let (ay, am) = parse_month(a);
        let (by, bm) = parse_month(b);
        let expected = if am == 12 { (ay + 1, 1) } else { (ay, am + 1) };
        assert_eq!((by, bm), expected, "months must be adjacent (no gaps)");
    }
}

fn parse_month(s: &str) -> (i32, u32) {
    let mut parts = s.split('-');
    let y: i32 = parts.next().unwrap().parse().unwrap();
    let m: u32 = parts.next().unwrap().parse().unwrap();
    (y, m)
}

// ── Test 3: months with no allocation show zero allocated ───────────────

#[test]
fn months_with_no_allocation_show_zero_allocated() {
    // Only April 2026 has an allocation override; every other month has
    // neither override nor default_monthly, so they should all show 0.
    let toml = toml_with_envelopes(
        "[[envelope]]
name = \"Food\"
accounts = [\"expenses:food:groceries\", \"expenses:food:restaurants\"]
default_monthly = \"0\"
rollover = false

[envelope_allocations.\"2026-04\"]
Food = \"500.00\"
",
    );
    let (_d, path) = fixture_dir(&toml);
    let store = GleanStore::from_dir(&path).unwrap();
    let history = store.get_envelope_history_as_of("Food", 6, as_of()).unwrap();
    // Only the entry whose month matches 2026-04 should have allocated > 0.
    for point in &history.points {
        if point.month == "2026-04" {
            assert_eq!(point.allocated, dec!(500.00), "April has explicit override");
        } else {
            assert_eq!(
                point.allocated,
                dec!(0),
                "{}: no allocation and default_monthly=0 → zero",
                point.month,
            );
        }
    }
}

// ── Test 4: months with no spending show zero spent ─────────────────────

#[test]
fn months_with_no_spending_show_zero_spent() {
    // Gas envelope — only the April transaction should land; everything
    // else is zero.
    let toml = toml_with_envelopes(
        "[[envelope]]
name = \"Gas\"
accounts = [\"expenses:transportation:gas\"]
default_monthly = \"200.00\"
rollover = false
",
    );
    let (_d, path) = fixture_dir(&toml);
    let store = GleanStore::from_dir(&path).unwrap();
    let history = store.get_envelope_history_as_of("Gas", 6, as_of()).unwrap();
    let mut april_spent = None;
    for point in &history.points {
        if point.month == "2026-04" {
            april_spent = Some(point.spent);
        } else {
            assert_eq!(
                point.spent,
                dec!(0),
                "{}: no gas transactions that month → zero spent",
                point.month,
            );
        }
    }
    assert_eq!(april_spent, Some(dec!(60.00)), "April gas charge must be $60");
}

// ── Test 5: account prefix binding respected ────────────────────────────

#[test]
fn history_respects_account_prefix_binding() {
    // A Food envelope bound ONLY to groceries (not restaurants) should
    // exclude every Burrito Place/Sample Bistro charge and include only the
    // grocery charges for each month.
    let toml = toml_with_envelopes(
        "[[envelope]]
name = \"Groceries\"
accounts = [\"expenses:food:groceries\"]
default_monthly = \"400.00\"
rollover = false
",
    );
    let (_d, path) = fixture_dir(&toml);
    let store = GleanStore::from_dir(&path).unwrap();
    let history = store
        .get_envelope_history_as_of("Groceries", 6, as_of())
        .unwrap();

    // Build a month → spent map for easier assertion
    let mut by_month = std::collections::HashMap::new();
    for p in &history.points {
        by_month.insert(p.month.clone(), p.spent);
    }

    // November: $100 groceries; no restaurants
    assert_eq!(by_month["2025-11"], dec!(100.00));
    // December: $200; January: $150; February: $175
    assert_eq!(by_month["2025-12"], dec!(200.00));
    assert_eq!(by_month["2026-01"], dec!(150.00));
    assert_eq!(by_month["2026-02"], dec!(175.00));
    // March: ONLY the $300 Grocermart (restaurants excluded — $50 Burrito Place NOT counted)
    assert_eq!(
        by_month["2026-03"],
        dec!(300.00),
        "envelope bound to groceries must exclude restaurants in March"
    );
    // April: ONLY the $200 Corner Grocery (restaurants excluded — $120 Sample Bistro NOT counted)
    assert_eq!(
        by_month["2026-04"],
        dec!(200.00),
        "envelope bound to groceries must exclude restaurants in April"
    );
}

// ── Test 6: crossing year boundary ──────────────────────────────────────

#[test]
fn boundary_month_computes_correctly() {
    // Requesting 6 months ending April 2026 must span 2025-11 ... 2026-04
    // — i.e., cross the year boundary cleanly.
    let toml = toml_with_envelopes(
        "[[envelope]]
name = \"Food\"
accounts = [\"expenses:food:groceries\", \"expenses:food:restaurants\"]
default_monthly = \"500.00\"
rollover = false
",
    );
    let (_d, path) = fixture_dir(&toml);
    let store = GleanStore::from_dir(&path).unwrap();
    let history = store.get_envelope_history_as_of("Food", 6, as_of()).unwrap();
    let months: Vec<String> = history.points.iter().map(|p| p.month.clone()).collect();
    // The chronological list must contain both a November 2025 and a
    // January 2026 entry (i.e., span the year boundary).
    assert!(months.iter().any(|m| m == "2025-11"),
        "expected 2025-11 in history; got {:?}", months);
    assert!(months.iter().any(|m| m == "2026-01"),
        "expected 2026-01 in history; got {:?}", months);
    // And no gap: consecutive months only
    for window in history.points.windows(2) {
        let a = parse_month(&window[0].month);
        let b = parse_month(&window[1].month);
        let expected = if a.1 == 12 { (a.0 + 1, 1) } else { (a.0, a.1 + 1) };
        assert_eq!((b.0, b.1), expected,
            "boundary must not break sequence: {} -> {}", window[0].month, window[1].month);
    }
}

// ── Bonus: get_all_envelope_histories ────────────────────────────────────

#[test]
fn get_all_envelope_histories_returns_one_per_envelope() {
    let toml = toml_with_envelopes(
        "[[envelope]]
name = \"Food\"
accounts = [\"expenses:food:groceries\", \"expenses:food:restaurants\"]
default_monthly = \"500.00\"
rollover = false

[[envelope]]
name = \"Gas\"
accounts = [\"expenses:transportation:gas\"]
default_monthly = \"200.00\"
rollover = false
",
    );
    let (_d, path) = fixture_dir(&toml);
    let store = GleanStore::from_dir(&path).unwrap();
    let all = store.get_all_envelope_histories(6).unwrap();
    assert_eq!(all.len(), 2, "two envelopes configured => two histories");
    let names: Vec<&str> = all.iter().map(|h| h.envelope_name.as_str()).collect();
    assert!(names.contains(&"Food"));
    assert!(names.contains(&"Gas"));
    for h in &all {
        assert_eq!(h.points.len(), 6);
    }
}

// ── months bounds check ─────────────────────────────────────────────────

#[test]
fn get_envelope_history_rejects_zero_months() {
    let toml = toml_with_envelopes(
        "[[envelope]]
name = \"Food\"
accounts = [\"expenses:food:groceries\"]
default_monthly = \"500.00\"
rollover = false
",
    );
    let (_d, path) = fixture_dir(&toml);
    let store = GleanStore::from_dir(&path).unwrap();

    let err = store.get_envelope_history("Food", 0).unwrap_err();
    assert!(matches!(err, GleanError::ValidationError(_)));

    let err = store.get_all_envelope_histories(0).unwrap_err();
    assert!(matches!(err, GleanError::ValidationError(_)));
}

#[test]
fn get_envelope_history_rejects_absurdly_large_window() {
    let toml = toml_with_envelopes(
        "[[envelope]]
name = \"Food\"
accounts = [\"expenses:food:groceries\"]
default_monthly = \"500.00\"
rollover = false
",
    );
    let (_d, path) = fixture_dir(&toml);
    let store = GleanStore::from_dir(&path).unwrap();

    // 25 > MAX_HISTORY_MONTHS (24). Prevents a runaway query loop.
    let err = store.get_envelope_history("Food", 25).unwrap_err();
    assert!(matches!(err, GleanError::ValidationError(_)));
}
