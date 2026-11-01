//! Envelope budgeting — core computation tests.
//!
//! Covers spec §Tests 1–11: spent vs allocated, override vs default,
//! rollover semantics (positive carries, negative clamps to zero),
//! multi-prefix envelopes, transfer exclusion, reimbursement subtraction.

use glean_core::store::GleanStore;
use rust_decimal_macros::dec;
use std::fs;
use std::path::PathBuf;
use tempfile::{tempdir, TempDir};

/// Base journal text used by most envelope tests. Covers two envelopes
/// (Food and Gas) across March + April 2026, plus one asset-to-asset
/// transfer that MUST NOT be counted as a food expense.
const BASE_JOURNAL: &str = "\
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

2026-04-15 ! Transfer to savings
    assets:savings  $500.00
    assets:checking
";

const MINIMAL_ACCOUNTS: &str = "account assets:checking
account assets:savings
account liabilities:credit:amex
account expenses:food:groceries
account expenses:food:restaurants
account expenses:transportation:gas
";

/// Write the standard fixture dir (glean.toml with custom body + default
/// journal + default accounts file) to a fresh tempdir and return both.
fn fixture_dir(toml_body: &str) -> (TempDir, PathBuf) {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), toml_body).unwrap();
    fs::write(dir.path().join("accounts.journal"), MINIMAL_ACCOUNTS).unwrap();
    fs::write(dir.path().join("envelopes.journal"), BASE_JOURNAL).unwrap();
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

// ── Test 1: no envelopes defined → empty vec ─────────────────────────────

#[test]
fn compute_envelope_status_no_envelopes_defined() {
    let toml = toml_with_envelopes("");
    let (_d, path) = fixture_dir(&toml);
    let store = GleanStore::from_dir(&path).unwrap();
    let status = store.get_envelope_status(2026, 4).unwrap();
    assert!(status.is_empty(), "no envelopes configured → empty status vec");
}

// ── Test 2: single envelope under budget (Gas in April, no rollover, no history) ──

#[test]
fn single_envelope_under_budget() {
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
    let status = store.get_envelope_status(2026, 4).unwrap();
    assert_eq!(status.len(), 1);
    let gas = &status[0];
    assert_eq!(gas.name, "Gas");
    assert_eq!(gas.allocated, dec!(200.00));
    assert_eq!(gas.spent,     dec!(60.00));
    assert_eq!(gas.carryover, dec!(0));
    assert_eq!(gas.available, dec!(140.00));
    assert!(!gas.is_overspent());
}

// ── Test 3: single envelope overspent ────────────────────────────────────

#[test]
fn single_envelope_overspent() {
    // Food envelope capped at $250 in April but $200 + $120 = $320 spent.
    let toml = toml_with_envelopes(
        "[[envelope]]
name = \"Food\"
accounts = [\"expenses:food:groceries\", \"expenses:food:restaurants\"]
default_monthly = \"250.00\"
rollover = false
",
    );
    let (_d, path) = fixture_dir(&toml);
    let store = GleanStore::from_dir(&path).unwrap();
    let status = store.get_envelope_status(2026, 4).unwrap();
    let food = &status[0];
    assert_eq!(food.spent,     dec!(320.00));
    assert_eq!(food.allocated, dec!(250.00));
    assert_eq!(food.available, dec!(-70.00));
    assert!(food.is_overspent(), "available < 0 must set overspent");
}

// ── Test 4: rollover=true carries positive prior-month balance ──────────

#[test]
fn rollover_true_carries_positive_balance() {
    // Food envelope with allocation history in March (prior month):
    //   March: allocated 400, spent 300 (Grocermart) + 50 (Burrito Place) = 350 → +50 left.
    //   April: allocated 300 via override → carryover of 50 from March.
    //   April spent: 200 (TJ) + 120 (Sample Bistro) = 320.
    //   Available = 300 + 50 - 320 = 30.
    let toml = toml_with_envelopes(
        "[[envelope]]
name = \"Food\"
accounts = [\"expenses:food:groceries\", \"expenses:food:restaurants\"]
default_monthly = \"400.00\"
rollover = true

[envelope_allocations.\"2026-03\"]
Food = \"400.00\"

[envelope_allocations.\"2026-04\"]
Food = \"300.00\"
",
    );
    let (_d, path) = fixture_dir(&toml);
    let store = GleanStore::from_dir(&path).unwrap();
    let status = store.get_envelope_status(2026, 4).unwrap();
    let food = &status[0];
    assert_eq!(food.allocated, dec!(300.00));
    assert_eq!(food.spent,     dec!(320.00));
    assert_eq!(food.carryover, dec!(50.00));
    assert_eq!(food.available, dec!(30.00));
    assert!(!food.is_overspent());
}

// ── Test 5: rollover=false ignores prior month ──────────────────────────

#[test]
fn rollover_false_ignores_prior_month() {
    // Same history as above but rollover=false.
    let toml = toml_with_envelopes(
        "[[envelope]]
name = \"Food\"
accounts = [\"expenses:food:groceries\", \"expenses:food:restaurants\"]
default_monthly = \"400.00\"
rollover = false

[envelope_allocations.\"2026-03\"]
Food = \"400.00\"

[envelope_allocations.\"2026-04\"]
Food = \"300.00\"
",
    );
    let (_d, path) = fixture_dir(&toml);
    let store = GleanStore::from_dir(&path).unwrap();
    let status = store.get_envelope_status(2026, 4).unwrap();
    let food = &status[0];
    assert_eq!(food.carryover, dec!(0));
    // Available = 300 - 320 = -20
    assert_eq!(food.available, dec!(-20.00));
    assert!(food.is_overspent());
}

// ── Test 6: rollover clamps negative carryover to zero ──────────────────

#[test]
fn rollover_clamps_negative_carryover_to_zero() {
    // March: allocated 100, spent 350 → -250 overspend. YNAB classic rule:
    // that negative does NOT reduce the April envelope; red stays on March.
    let toml = toml_with_envelopes(
        "[[envelope]]
name = \"Food\"
accounts = [\"expenses:food:groceries\", \"expenses:food:restaurants\"]
default_monthly = \"100.00\"
rollover = true

[envelope_allocations.\"2026-03\"]
Food = \"100.00\"

[envelope_allocations.\"2026-04\"]
Food = \"400.00\"
",
    );
    let (_d, path) = fixture_dir(&toml);
    let store = GleanStore::from_dir(&path).unwrap();
    let status = store.get_envelope_status(2026, 4).unwrap();
    let food = &status[0];
    assert_eq!(food.carryover, dec!(0), "overspent March must NOT bleed into April");
    assert_eq!(food.allocated, dec!(400.00));
    assert_eq!(food.spent,     dec!(320.00));
    assert_eq!(food.available, dec!(80.00));
    assert!(!food.is_overspent());
}

// ── Test 7: per-month override takes precedence ─────────────────────────

#[test]
fn per_month_override_takes_precedence() {
    // default_monthly = 600, but April override = 650.
    let toml = toml_with_envelopes(
        "[[envelope]]
name = \"Food\"
accounts = [\"expenses:food:groceries\", \"expenses:food:restaurants\"]
default_monthly = \"600.00\"
rollover = false

[envelope_allocations.\"2026-04\"]
Food = \"650.00\"
",
    );
    let (_d, path) = fixture_dir(&toml);
    let store = GleanStore::from_dir(&path).unwrap();
    let food = &store.get_envelope_status(2026, 4).unwrap()[0];
    assert_eq!(food.allocated, dec!(650.00), "override must beat default");
}

// ── Test 8: missing override falls back to default_monthly ──────────────

#[test]
fn missing_override_falls_back_to_default_monthly() {
    let toml = toml_with_envelopes(
        "[[envelope]]
name = \"Food\"
accounts = [\"expenses:food:groceries\", \"expenses:food:restaurants\"]
default_monthly = \"600.00\"
rollover = false
",
    );
    let (_d, path) = fixture_dir(&toml);
    let store = GleanStore::from_dir(&path).unwrap();
    let food = &store.get_envelope_status(2026, 4).unwrap()[0];
    assert_eq!(food.allocated, dec!(600.00));
}

// ── Test 9: envelope with multiple prefixes sums all ────────────────────

#[test]
fn envelope_with_multiple_prefixes_sums_all() {
    // Food = groceries + restaurants. April: 200 + 120 = 320.
    let toml = toml_with_envelopes(
        "[[envelope]]
name = \"Food\"
accounts = [\"expenses:food:groceries\", \"expenses:food:restaurants\"]
default_monthly = \"1000.00\"
rollover = false
",
    );
    let (_d, path) = fixture_dir(&toml);
    let store = GleanStore::from_dir(&path).unwrap();
    let food = &store.get_envelope_status(2026, 4).unwrap()[0];
    assert_eq!(food.spent, dec!(320.00),
               "multi-prefix envelope must sum postings across all prefixes");
}

// ── Test 10: transfers are not counted in envelope spend ────────────────

#[test]
fn transfers_not_counted_in_envelope_spend() {
    // The $500 transfer to savings lands on assets:* accounts only —
    // any envelope that only names expenses:* prefixes must ignore it.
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
    let gas = &store.get_envelope_status(2026, 4).unwrap()[0];
    // Only the $60 gas charge. The $500 transfer must not appear.
    assert_eq!(gas.spent, dec!(60.00),
               "transfers to asset accounts must not be counted as envelope spend");
}

// ── Test 11: reimbursement reduces spent via posting-level sum ──────────
//
// The core engine subtracts reimbursements at the posting level (see
// `reimbursement.rs`). Envelopes rely on the same posting sums, so the
// reimbursement mechanism is "free" — we verify that a reimbursed expense
// posting is reflected in the envelope's `spent` figure.
#[test]
fn reimbursement_reduces_spent_via_existing_mechanism() {
    // Fresh tempdir with a reimbursement journal. The expense is $200;
    // the reimbursement transaction posts -$200 to expenses:food:groceries
    // (the existing Glean convention for offsetting reimbursements).
    let dir = tempdir().unwrap();
    let toml = toml_with_envelopes(
        "[[envelope]]
name = \"Food\"
accounts = [\"expenses:food:groceries\"]
default_monthly = \"500.00\"
rollover = false
",
    );
    fs::write(dir.path().join("glean.toml"), &toml).unwrap();
    fs::write(dir.path().join("accounts.journal"),
              "account expenses:food:groceries
account assets:checking
account liabilities:credit:amex
").unwrap();
    fs::write(dir.path().join("april.journal"), "\
2026-04-03 * Grocery purchase
    expenses:food:groceries  $200.00
    liabilities:credit:amex  -$200.00

2026-04-20 * Friend Venmos me back
    assets:checking  $75.00
    expenses:food:groceries  -$75.00
").unwrap();
    let store = GleanStore::from_dir(dir.path()).unwrap();
    let food = &store.get_envelope_status(2026, 4).unwrap()[0];
    // Net spent = 200 - 75 = 125.
    assert_eq!(food.spent, dec!(125.00),
               "reimbursement posting must reduce envelope spent");
}

// ── YNAB goals ──────────────────────────────────────────────────────────

use chrono::NaiveDate;
use glean_core::analytics::envelopes::compute_goal_status;
use glean_core::models::config::{Envelope, EnvelopeGoal};

fn status_stub(name: &str, allocated: Decimal, spent: Decimal, available: Decimal)
    -> glean_core::analytics::envelopes::EnvelopeStatus
{
    glean_core::analytics::envelopes::EnvelopeStatus {
        name:      name.to_string(),
        accounts:  vec![],
        allocated,
        spent,
        carryover: Decimal::ZERO,
        available,
        rollover:  true,
        goal:      None,
    }
}

use rust_decimal::Decimal;

#[test]
fn compute_goal_status_target_balance_progress() {
    let env = Envelope {
        name:            "Emergency Fund".into(),
        accounts:        vec!["assets:savings:emergency".into()],
        default_monthly: "100.00".into(),
        rollover:        true,
        goal: Some(EnvelopeGoal {
            kind:        "target_balance".into(),
            amount:      "5000.00".into(),
            target_date: None,
        }),
    };
    // available = 2500, target = 5000 → progress = 0.5
    let status = status_stub("Emergency Fund", dec!(100), dec!(0), dec!(2500));
    let today  = NaiveDate::from_ymd_opt(2026, 4, 18).unwrap();
    let g = compute_goal_status(&env, &status, today).unwrap();
    assert_eq!(g.kind, "target_balance");
    assert_eq!(g.amount, dec!(5000));
    assert_eq!(g.progress, dec!(0.5));
    assert!(g.needed_per_month.is_none(), "target_balance has no monthly plan");
    assert!(g.target_date.is_none());

    // Fully funded → progress clamps to 1.0
    let full = status_stub("Emergency Fund", dec!(100), dec!(0), dec!(6000));
    let gf   = compute_goal_status(&env, &full, today).unwrap();
    assert_eq!(gf.progress, Decimal::ONE, "progress must clamp at 1.0");
    assert!(gf.on_track);
}

#[test]
fn compute_goal_status_target_by_date_needed_per_month() {
    let env = Envelope {
        name:            "Christmas".into(),
        accounts:        vec!["expenses:gifts:christmas".into()],
        default_monthly: "50.00".into(),
        rollover:        true,
        goal: Some(EnvelopeGoal {
            kind:        "target_by_date".into(),
            amount:      "1400.00".into(),
            target_date: Some("2026-12-01".into()),
        }),
    };
    // As of April 18, 2026: ~227 days to December 1 → 8 months remaining (ceil).
    // Available = 200 → progress = 200/1400 ≈ 0.1429.
    // Needed per month = (1400 - 200) / 8 = 150
    let status = status_stub("Christmas", dec!(50), dec!(0), dec!(200));
    let today  = NaiveDate::from_ymd_opt(2026, 4, 18).unwrap();
    let g = compute_goal_status(&env, &status, today).unwrap();
    assert_eq!(g.kind, "target_by_date");
    assert_eq!(g.target_date.as_deref(), Some("2026-12-01"));
    assert_eq!(g.amount, dec!(1400));
    let needed = g.needed_per_month.expect("target_by_date must compute needed_per_month");
    assert_eq!(needed, dec!(150),
               "(1400-200)/8 = 150 (ceil-8-months from 2026-04-18 to 2026-12-01)");
}

#[test]
fn compute_goal_status_monthly_funding_progress() {
    let env = Envelope {
        name:            "Food".into(),
        accounts:        vec!["expenses:food".into()],
        default_monthly: "600.00".into(),
        rollover:        false,
        goal: Some(EnvelopeGoal {
            kind:        "monthly_funding".into(),
            amount:      "600.00".into(),
            target_date: None,
        }),
    };
    // allocated_this_month = 450, target = 600 → progress = 0.75
    let status = status_stub("Food", dec!(450), dec!(0), dec!(450));
    let today  = NaiveDate::from_ymd_opt(2026, 4, 18).unwrap();
    let g = compute_goal_status(&env, &status, today).unwrap();
    assert_eq!(g.kind, "monthly_funding");
    assert_eq!(g.progress, dec!(0.75));
    // Fully funded
    let full   = status_stub("Food", dec!(600), dec!(0), dec!(600));
    let gf     = compute_goal_status(&env, &full, today).unwrap();
    assert_eq!(gf.progress, Decimal::ONE);
    assert!(gf.on_track);
}

#[test]
fn compute_goal_status_target_by_date_is_overdue_flag() {
    // Today is AFTER target_date: the goal is overdue. The old code silently
    // reported "fund the full gap in one month" without signaling the UI.
    let env = Envelope {
        name:            "Car Registration".into(),
        accounts:        vec!["expenses:auto:registration".into()],
        default_monthly: "25.00".into(),
        rollover:        true,
        goal: Some(EnvelopeGoal {
            kind:        "target_by_date".into(),
            amount:      "300.00".into(),
            target_date: Some("2026-03-01".into()), // two months ago
        }),
    };
    let status = status_stub("Car Registration", dec!(50), dec!(0), dec!(100));
    let today  = NaiveDate::from_ymd_opt(2026, 4, 18).unwrap();
    let g = compute_goal_status(&env, &status, today).unwrap();
    assert!(g.is_overdue, "target_date in the past must set is_overdue = true");

    // Not-overdue case (future target_date) must leave is_overdue = false.
    let env_future = Envelope {
        name:            "Christmas".into(),
        accounts:        vec!["expenses:gifts:christmas".into()],
        default_monthly: "50.00".into(),
        rollover:        true,
        goal: Some(EnvelopeGoal {
            kind:        "target_by_date".into(),
            amount:      "300.00".into(),
            target_date: Some("2026-12-01".into()),
        }),
    };
    let g2 = compute_goal_status(&env_future, &status, today).unwrap();
    assert!(!g2.is_overdue, "future target_date must leave is_overdue = false");
}

#[test]
fn envelope_with_no_goal_returns_none_goal_status() {
    let env = Envelope {
        name:            "Misc".into(),
        accounts:        vec!["expenses:misc".into()],
        default_monthly: "100.00".into(),
        rollover:        true,
        goal:            None,
    };
    let status = status_stub("Misc", dec!(100), dec!(0), dec!(100));
    let today  = NaiveDate::from_ymd_opt(2026, 4, 18).unwrap();
    assert!(compute_goal_status(&env, &status, today).is_none(),
            "no goal → compute_goal_status must return None");
}
