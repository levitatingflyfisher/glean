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
            auto: false,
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
    // `C:C-13`: both config spellings report the canonical label.
    assert_eq!(g.kind, "monthly_refill");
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

// ── C-05: `rollover = true` carried nothing without an `[envelope_allocations]` key ──

/// Write a fixture dir with a caller-supplied journal (the module's
/// `fixture_dir` always writes `BASE_JOURNAL`).
fn fixture_dir_with_journal(toml_body: &str, journal: &str) -> (TempDir, PathBuf) {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), toml_body).unwrap();
    fs::write(dir.path().join("accounts.journal"), MINIMAL_ACCOUNTS).unwrap();
    fs::write(dir.path().join("envelopes.journal"), journal).unwrap();
    let path = dir.path().to_path_buf();
    (dir, path)
}

const TWO_MONTH_JOURNAL: &str = "\
2026-01-10 * Corner store
    expenses:food:groceries  $100.00
    liabilities:credit:amex  -$100.00

2026-02-10 * Corner store
    expenses:food:groceries  $100.00
    liabilities:credit:amex  -$100.00
";

/// The carryover walk was anchored to the earliest `[envelope_allocations]` key
/// in the *whole config*. A household that sets `default_monthly` and never
/// writes a per-month allocation has no such key, so `earliest` was `None` and
/// every `rollover = true` envelope reported `carryover = 0` forever — the
/// feature the flag names did nothing, silently, for the config shape a
/// household is most likely to write. Report `C:C-05`.
#[test]
fn c_05_rollover_carries_with_no_envelope_allocations_key_at_all() {
    let toml = toml_with_envelopes(
        "[[envelope]]
name = \"Groceries\"
accounts = [\"expenses:food:groceries\"]
default_monthly = \"600.00\"
rollover = true
",
    );
    let (_d, path) = fixture_dir_with_journal(&toml, TWO_MONTH_JOURNAL);
    let store = GleanStore::from_dir(&path).unwrap();

    // January is the anchor month: nothing carries into it.
    let jan = &store.get_envelope_status(2026, 1).unwrap()[0];
    assert_eq!(jan.carryover, dec!(0));
    assert_eq!(jan.available, dec!(500.00), "600 allocated - 100 spent");

    // February must carry January's $500 surplus.
    let feb = &store.get_envelope_status(2026, 2).unwrap()[0];
    assert_eq!(feb.allocated, dec!(600.00));
    assert_eq!(feb.spent,     dec!(100.00));
    assert_eq!(feb.carryover, dec!(500.00), "January's surplus must roll forward");
    assert_eq!(feb.available, dec!(1000.00), "600 allocated + 500 carried - 100 spent");
}

/// The other half of the same global anchor: an envelope that did not exist
/// before some other envelope's earliest allocation key accrued phantom
/// `default_monthly` carryover for months it was never funded in. Anchoring per
/// envelope is what fixes both halves — anchoring globally to "earliest month
/// with spending" would fix only the first.
#[test]
fn c_05_a_later_envelope_accrues_no_phantom_carryover() {
    const JOURNAL: &str = "\
2026-01-10 * Corner store
    expenses:food:groceries  $100.00
    liabilities:credit:amex  -$100.00

2026-02-10 * Corner store
    expenses:food:groceries  $100.00
    liabilities:credit:amex  -$100.00

2026-02-14 * Olive Garden
    expenses:food:restaurants  $50.00
    liabilities:credit:amex    -$50.00
";
    let toml = toml_with_envelopes(
        "[[envelope]]
name = \"Groceries\"
accounts = [\"expenses:food:groceries\"]
default_monthly = \"600.00\"
rollover = true

[[envelope]]
name = \"Dining\"
accounts = [\"expenses:food:restaurants\"]
default_monthly = \"200.00\"
rollover = true

[envelope_allocations.\"2026-01\"]
Groceries = \"600.00\"
",
    );
    let (_d, path) = fixture_dir_with_journal(&toml, JOURNAL);
    let store = GleanStore::from_dir(&path).unwrap();
    let feb = store.get_envelope_status(2026, 2).unwrap();

    let groceries = feb.iter().find(|e| e.name == "Groceries").unwrap();
    assert_eq!(groceries.carryover, dec!(500.00), "Groceries is anchored at its January key");

    let dining = feb.iter().find(|e| e.name == "Dining").unwrap();
    assert_eq!(
        dining.carryover, dec!(0),
        "Dining had no January allocation and no January spending — it must not \
         accrue a month of default_monthly it never had"
    );
    assert_eq!(dining.available, dec!(150.00), "200 allocated - 50 spent");
}

// ── C-06: goal status was evaluated against the wall clock, whatever month was asked for ──

const VACATION_TOML_BODY: &str = "[[envelope]]
name = \"Vacation\"
accounts = [\"assets:savings\"]
default_monthly = \"0.00\"
rollover = true
goal = { kind = \"target_by_date\", amount = \"1500.00\", target_date = \"2026-12-01\" }
";

/// `(year, month)` drove allocation and spend; `days`, `is_overdue` and
/// `months_remaining` came from `chrono::Local::now()` inside the same function.
/// Asking for 2026-01, 2026-08 and 2027-01 returned identical goal arithmetic —
/// including `is_overdue = false` for January 2027, a month *after* the goal's
/// 2026-12-01 deadline. Report `C:C-06`.
#[test]
fn c_06_envelope_status_as_of_uses_the_month_it_was_asked_for() {
    let toml = toml_with_envelopes(VACATION_TOML_BODY);
    let (_d, path) = fixture_dir_with_journal(&toml, "");
    let store = GleanStore::from_dir(&path).unwrap();

    let goal_at = |y: i32, m: u32, d: (i32, u32, u32)| {
        let today = NaiveDate::from_ymd_opt(d.0, d.1, d.2).unwrap();
        store.get_envelope_status_as_of(y, m, today).unwrap()[0]
            .goal
            .clone()
            .expect("the envelope has a target_by_date goal")
    };

    // A month after the deadline is overdue, and the whole remaining gap is the
    // monthly number (the UI renders that as "catch up immediately").
    let jan27 = goal_at(2027, 1, (2027, 1, 31));
    assert!(jan27.is_overdue, "January 2027 is after the 2026-12-01 deadline");
    assert_eq!(jan27.needed_per_month, Some(dec!(1500.00)));

    // The report's wall-clock observation, now reproduced deterministically.
    let aug26 = goal_at(2026, 8, (2026, 8, 25));
    assert!(!aug26.is_overdue);
    assert_eq!(aug26.needed_per_month, Some(dec!(375.00)), "(1500 - 0) / 4 months");

    // January 2026 has ten more months of runway than August does, so it cannot
    // report the same monthly number. Before the fix all three were identical.
    let jan26 = goal_at(2026, 1, (2026, 1, 31));
    assert!(!jan26.is_overdue);
    assert_ne!(
        jan26.needed_per_month, aug26.needed_per_month,
        "eleven months of runway must not report August's four-month figure"
    );
    assert_eq!(jan26.needed_per_month, Some(dec!(1500.00) / rust_decimal::Decimal::from(11))); // made-up amount
}

/// The wall-clock entry point is a wrapper passing
/// `min(Local::now(), end_of_requested_month)`, so a month already in the past
/// is evaluated at its own end rather than at today.
#[test]
fn c_06_wall_clock_wrapper_clamps_to_the_end_of_a_past_month() {
    let toml = toml_with_envelopes(VACATION_TOML_BODY);
    let (_d, path) = fixture_dir_with_journal(&toml, "");
    let store = GleanStore::from_dir(&path).unwrap();

    let end_of_jan = NaiveDate::from_ymd_opt(2026, 1, 31).unwrap();
    let wall     = store.get_envelope_status(2026, 1).unwrap()[0].goal.clone().unwrap();
    let clamped  = store.get_envelope_status_as_of(2026, 1, end_of_jan).unwrap()[0]
        .goal.clone().unwrap();
    assert_eq!(
        wall.needed_per_month, clamped.needed_per_month,
        "asking for January must evaluate the goal at the end of January"
    );
    assert_eq!(wall.is_overdue, clamped.is_overdue);
}

// ── C-17: `target_by_date` reported `on_track = true` at 0 % progress ────────

fn vacation_goal(target_date: &str) -> Envelope {
    Envelope {
        name:            "Vacation".into(),
        accounts:        vec!["assets:savings".into()],
        default_monthly: "0.00".into(),
        rollover:        true,
        goal: Some(EnvelopeGoal {
            kind:        "target_by_date".into(),
            amount:      "1500.00".into(),
            target_date: Some(target_date.into()),
        }),
    }
}

/// The code set `expected = ZERO` for the not-met/not-overdue case and tested
/// `progress >= expected`, which is true at **zero** — so every unmet,
/// not-yet-overdue goal reported `on_track = true` and the flag carried no
/// information until the deadline passed. Report `C:C-17`.
#[test]
fn c_17_target_by_date_at_zero_progress_is_not_on_track() {
    let env    = vacation_goal("2026-12-01");
    let today  = NaiveDate::from_ymd_opt(2026, 8, 25).unwrap();
    let status = status_stub("Vacation", dec!(0), dec!(0), dec!(0));

    let g = compute_goal_status(&env, &status, today).unwrap();
    assert_eq!(g.progress, Decimal::ZERO);
    assert!(!g.is_overdue, "the deadline has not passed");
    assert!(!g.on_track, "$0.00 saved toward a $1,500.00 goal is not on track");
    assert_eq!(g.needed_per_month, Some(dec!(375.00)));
}

/// The comment's own leniency rule, now true: any positive progress counts
/// while the deadline is still ahead.
#[test]
fn c_17_target_by_date_with_some_progress_is_on_track() {
    let env    = vacation_goal("2026-12-01");
    let today  = NaiveDate::from_ymd_opt(2026, 8, 25).unwrap();
    let status = status_stub("Vacation", dec!(0), dec!(0), dec!(1));
    let g = compute_goal_status(&env, &status, today).unwrap();
    assert!(g.progress > Decimal::ZERO);
    assert!(g.on_track, "any positive progress before the deadline counts");
}

/// A met goal is on track whatever the date; an overdue unmet one never is,
/// however much was saved.
#[test]
fn c_17_met_and_overdue_goals_keep_their_existing_verdicts() {
    let today = NaiveDate::from_ymd_opt(2026, 8, 25).unwrap();

    let met = compute_goal_status(
        &vacation_goal("2026-12-01"),
        &status_stub("Vacation", dec!(0), dec!(0), dec!(1500)),
        today,
    ).unwrap();
    assert_eq!(met.progress, Decimal::ONE);
    assert!(met.on_track);

    let overdue_met = compute_goal_status(
        &vacation_goal("2026-03-01"),
        &status_stub("Vacation", dec!(0), dec!(0), dec!(1500)),
        today,
    ).unwrap();
    assert!(overdue_met.is_overdue);
    assert!(overdue_met.on_track, "an already-met goal stays on track past its date");

    let overdue_partial = compute_goal_status(
        &vacation_goal("2026-03-01"),
        &status_stub("Vacation", dec!(0), dec!(0), dec!(750)),
        today,
    ).unwrap();
    assert!(overdue_partial.is_overdue);
    assert!(!overdue_partial.on_track, "an overdue unmet goal is never on track");
}
