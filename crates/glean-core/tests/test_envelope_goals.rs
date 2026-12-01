//! Phase 5c — YNAB-style goal progress (green / yellow / red).
//!
//! Per-goal-type semantics:
//! - `target_by_date`:  current = envelope.available, progress vs target,
//!   note = "N days remaining" or "N days overdue".
//! - `monthly_refill`:  current = envelope.allocated (this month),
//!   note = "Funded this month" / "Partially funded" / "Unfunded".
//!   (Accepted spelling: `monthly_refill` OR legacy `monthly_funding`.)
//! - `target_balance`:  current = envelope.available, progress vs target,
//!   note = None.
//!
//! Status thresholds are uniform across goal types:
//!   Green  ≥ 100%     Yellow ≥  50%     Red    <  50%
//! (For `monthly_refill`, 0 allocated also forces "Unfunded" note.)

use chrono::NaiveDate;
use glean_core::analytics::envelopes::{GoalProgress, GoalStatus};
use glean_core::store::GleanStore;
use rust_decimal::Decimal;
use rust_decimal_macros::dec;
use std::fs;
use std::path::PathBuf;
use tempfile::{tempdir, TempDir};

/// Empty journal (plus minimal accounts) so balances come purely from the
/// `[envelope_allocations]` config. Lets us poke `allocated`/`available`
/// values independently of journal entries.
const NO_TXNS_JOURNAL: &str = "";

const MINIMAL_ACCOUNTS: &str = "account assets:checking
account assets:savings:emergency
account expenses:food:groceries
account expenses:gifts:christmas
account expenses:auto:registration
";

fn fixture_dir(toml_body: &str, journal: &str) -> (TempDir, PathBuf) {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), toml_body).unwrap();
    fs::write(dir.path().join("accounts.journal"), MINIMAL_ACCOUNTS).unwrap();
    fs::write(dir.path().join("envelopes.journal"), journal).unwrap();
    let path = dir.path().to_path_buf();
    (dir, path)
}

fn toml_with(body: &str) -> String {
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

fn find<'a>(v: &'a [GoalProgress], name: &str) -> &'a GoalProgress {
    v.iter().find(|g| g.envelope_name == name)
        .unwrap_or_else(|| panic!("no goal progress for envelope {name:?} in {v:?}"))
}

// ── target_balance ──────────────────────────────────────────────────────────

#[test]
fn target_balance_above_target_is_green() {
    // allocation 6000, target 5000 → available 6000, pct 1.0, green.
    let toml = toml_with(
        "[[envelope]]
name = \"Emergency Fund\"
accounts = [\"assets:savings:emergency\"]
default_monthly = \"0.00\"
rollover = true
goal = { kind = \"target_balance\", amount = \"5000.00\" }

[envelope_allocations.\"2026-04\"]
\"Emergency Fund\" = \"6000.00\"
",
    );
    let (_d, path) = fixture_dir(&toml, NO_TXNS_JOURNAL);
    let store = GleanStore::from_dir(&path).unwrap();
    let as_of = NaiveDate::from_ymd_opt(2026, 4, 18).unwrap();
    let progs = store.get_goal_progress(as_of).unwrap();
    let g = find(&progs, "Emergency Fund");
    assert_eq!(g.goal_type, "target_balance");
    assert_eq!(g.target_amount, dec!(5000.00));
    assert_eq!(g.current, dec!(6000.00));
    assert_eq!(g.pct, Decimal::ONE, "pct must clamp to 1.0");
    assert_eq!(g.status, GoalStatus::Green);
}

#[test]
fn target_balance_at_target_exact_is_green() {
    let toml = toml_with(
        "[[envelope]]
name = \"Emergency Fund\"
accounts = [\"assets:savings:emergency\"]
default_monthly = \"0.00\"
rollover = true
goal = { kind = \"target_balance\", amount = \"5000.00\" }

[envelope_allocations.\"2026-04\"]
\"Emergency Fund\" = \"5000.00\"
",
    );
    let (_d, path) = fixture_dir(&toml, NO_TXNS_JOURNAL);
    let store = GleanStore::from_dir(&path).unwrap();
    let as_of = NaiveDate::from_ymd_opt(2026, 4, 18).unwrap();
    let progs = store.get_goal_progress(as_of).unwrap();
    let g = find(&progs, "Emergency Fund");
    assert_eq!(g.current, dec!(5000.00));
    assert_eq!(g.pct, Decimal::ONE);
    assert_eq!(g.status, GoalStatus::Green);
}

#[test]
fn target_balance_at_75_pct_is_yellow() {
    let toml = toml_with(
        "[[envelope]]
name = \"Emergency Fund\"
accounts = [\"assets:savings:emergency\"]
default_monthly = \"0.00\"
rollover = true
goal = { kind = \"target_balance\", amount = \"1000.00\" }

[envelope_allocations.\"2026-04\"]
\"Emergency Fund\" = \"750.00\"
",
    );
    let (_d, path) = fixture_dir(&toml, NO_TXNS_JOURNAL);
    let store = GleanStore::from_dir(&path).unwrap();
    let as_of = NaiveDate::from_ymd_opt(2026, 4, 18).unwrap();
    let progs = store.get_goal_progress(as_of).unwrap();
    let g = find(&progs, "Emergency Fund");
    assert_eq!(g.pct, dec!(0.75));
    assert_eq!(g.status, GoalStatus::Yellow);
}

#[test]
fn target_balance_at_40_pct_is_red() {
    let toml = toml_with(
        "[[envelope]]
name = \"Emergency Fund\"
accounts = [\"assets:savings:emergency\"]
default_monthly = \"0.00\"
rollover = true
goal = { kind = \"target_balance\", amount = \"1000.00\" }

[envelope_allocations.\"2026-04\"]
\"Emergency Fund\" = \"400.00\"
",
    );
    let (_d, path) = fixture_dir(&toml, NO_TXNS_JOURNAL);
    let store = GleanStore::from_dir(&path).unwrap();
    let as_of = NaiveDate::from_ymd_opt(2026, 4, 18).unwrap();
    let progs = store.get_goal_progress(as_of).unwrap();
    let g = find(&progs, "Emergency Fund");
    assert_eq!(g.pct, dec!(0.4));
    assert_eq!(g.status, GoalStatus::Red);
}

#[test]
fn target_balance_zero_balance_is_red_pct_clamped() {
    let toml = toml_with(
        "[[envelope]]
name = \"Emergency Fund\"
accounts = [\"assets:savings:emergency\"]
default_monthly = \"0.00\"
rollover = true
goal = { kind = \"target_balance\", amount = \"1000.00\" }
",
    );
    let (_d, path) = fixture_dir(&toml, NO_TXNS_JOURNAL);
    let store = GleanStore::from_dir(&path).unwrap();
    let as_of = NaiveDate::from_ymd_opt(2026, 4, 18).unwrap();
    let progs = store.get_goal_progress(as_of).unwrap();
    let g = find(&progs, "Emergency Fund");
    assert_eq!(g.current, dec!(0));
    assert_eq!(g.pct, Decimal::ZERO);
    assert_eq!(g.status, GoalStatus::Red);
}

// ── target_by_date ──────────────────────────────────────────────────────────

#[test]
fn target_by_date_on_schedule_with_days_remaining_note() {
    // target 1500 by 2026-12-01; as of 2026-04-18 with 1500 allocated
    // (fully funded) → green, note says days remaining.
    let toml = toml_with(
        "[[envelope]]
name = \"Christmas\"
accounts = [\"expenses:gifts:christmas\"]
default_monthly = \"0.00\"
rollover = true
goal = { kind = \"target_by_date\", amount = \"1500.00\", target_date = \"2026-12-01\" }

[envelope_allocations.\"2026-04\"]
Christmas = \"1500.00\"
",
    );
    let (_d, path) = fixture_dir(&toml, NO_TXNS_JOURNAL);
    let store = GleanStore::from_dir(&path).unwrap();
    let as_of = NaiveDate::from_ymd_opt(2026, 4, 18).unwrap();
    let progs = store.get_goal_progress(as_of).unwrap();
    let g = find(&progs, "Christmas");
    assert_eq!(g.goal_type, "target_by_date");
    assert_eq!(g.pct, Decimal::ONE);
    assert_eq!(g.status, GoalStatus::Green);
    let note = g.note.as_deref().unwrap_or("");
    assert!(note.contains("days remaining"), "note should describe days remaining, got {note:?}");
}

#[test]
fn target_by_date_half_funded_is_yellow() {
    // 750 of 1500 → 50% → yellow.
    let toml = toml_with(
        "[[envelope]]
name = \"Christmas\"
accounts = [\"expenses:gifts:christmas\"]
default_monthly = \"0.00\"
rollover = true
goal = { kind = \"target_by_date\", amount = \"1500.00\", target_date = \"2026-12-01\" }

[envelope_allocations.\"2026-04\"]
Christmas = \"750.00\"
",
    );
    let (_d, path) = fixture_dir(&toml, NO_TXNS_JOURNAL);
    let store = GleanStore::from_dir(&path).unwrap();
    let as_of = NaiveDate::from_ymd_opt(2026, 4, 18).unwrap();
    let progs = store.get_goal_progress(as_of).unwrap();
    let g = find(&progs, "Christmas");
    assert_eq!(g.pct, dec!(0.5));
    assert_eq!(g.status, GoalStatus::Yellow);
}

#[test]
fn target_by_date_quarter_funded_is_red() {
    // 375 of 1500 → 25% → red.
    let toml = toml_with(
        "[[envelope]]
name = \"Christmas\"
accounts = [\"expenses:gifts:christmas\"]
default_monthly = \"0.00\"
rollover = true
goal = { kind = \"target_by_date\", amount = \"1500.00\", target_date = \"2026-12-01\" }

[envelope_allocations.\"2026-04\"]
Christmas = \"375.00\"
",
    );
    let (_d, path) = fixture_dir(&toml, NO_TXNS_JOURNAL);
    let store = GleanStore::from_dir(&path).unwrap();
    let as_of = NaiveDate::from_ymd_opt(2026, 4, 18).unwrap();
    let progs = store.get_goal_progress(as_of).unwrap();
    let g = find(&progs, "Christmas");
    assert_eq!(g.pct, dec!(0.25));
    assert_eq!(g.status, GoalStatus::Red);
}

#[test]
fn target_by_date_overdue_and_underfunded_has_overdue_note() {
    // target_date = 2026-03-01, as_of = 2026-04-18 → 48 days overdue;
    // only 100 of 300 allocated → red + overdue note.
    let toml = toml_with(
        "[[envelope]]
name = \"Registration\"
accounts = [\"expenses:auto:registration\"]
default_monthly = \"0.00\"
rollover = true
goal = { kind = \"target_by_date\", amount = \"300.00\", target_date = \"2026-03-01\" }

[envelope_allocations.\"2026-04\"]
Registration = \"100.00\"
",
    );
    let (_d, path) = fixture_dir(&toml, NO_TXNS_JOURNAL);
    let store = GleanStore::from_dir(&path).unwrap();
    let as_of = NaiveDate::from_ymd_opt(2026, 4, 18).unwrap();
    let progs = store.get_goal_progress(as_of).unwrap();
    let g = find(&progs, "Registration");
    assert_eq!(g.status, GoalStatus::Red);
    let note = g.note.as_deref().unwrap_or("");
    assert!(note.contains("overdue"), "note should say 'overdue', got {note:?}");
    assert!(note.contains("48"), "note should report 48 days overdue, got {note:?}");
}

#[test]
fn target_by_date_pct_is_clamped_to_one() {
    // 2x over-funded (3000 vs 1500 target) → pct must cap at 1.0.
    let toml = toml_with(
        "[[envelope]]
name = \"Christmas\"
accounts = [\"expenses:gifts:christmas\"]
default_monthly = \"0.00\"
rollover = true
goal = { kind = \"target_by_date\", amount = \"1500.00\", target_date = \"2026-12-01\" }

[envelope_allocations.\"2026-04\"]
Christmas = \"3000.00\"
",
    );
    let (_d, path) = fixture_dir(&toml, NO_TXNS_JOURNAL);
    let store = GleanStore::from_dir(&path).unwrap();
    let as_of = NaiveDate::from_ymd_opt(2026, 4, 18).unwrap();
    let progs = store.get_goal_progress(as_of).unwrap();
    let g = find(&progs, "Christmas");
    assert_eq!(g.pct, Decimal::ONE, "over-funded must clamp at 1.0");
    assert_eq!(g.current, dec!(3000.00), "current reports raw balance, not clamped");
}

// ── monthly_refill ──────────────────────────────────────────────────────────

#[test]
fn monthly_refill_fully_funded_is_green() {
    // Allocated 600 of 600 target → green.
    let toml = toml_with(
        "[[envelope]]
name = \"Food\"
accounts = [\"expenses:food:groceries\"]
default_monthly = \"600.00\"
rollover = false
goal = { kind = \"monthly_refill\", amount = \"600.00\" }
",
    );
    let (_d, path) = fixture_dir(&toml, NO_TXNS_JOURNAL);
    let store = GleanStore::from_dir(&path).unwrap();
    let as_of = NaiveDate::from_ymd_opt(2026, 4, 18).unwrap();
    let progs = store.get_goal_progress(as_of).unwrap();
    let g = find(&progs, "Food");
    assert_eq!(g.goal_type, "monthly_refill");
    assert_eq!(g.current, dec!(600.00));
    assert_eq!(g.target_amount, dec!(600.00));
    assert_eq!(g.pct, Decimal::ONE);
    assert_eq!(g.status, GoalStatus::Green);
    assert_eq!(g.note.as_deref(), Some("Funded this month"));
}

#[test]
fn monthly_refill_partial_funding_is_yellow() {
    // Allocated 450 of 600 target → 75% → yellow.
    let toml = toml_with(
        "[[envelope]]
name = \"Food\"
accounts = [\"expenses:food:groceries\"]
default_monthly = \"450.00\"
rollover = false
goal = { kind = \"monthly_refill\", amount = \"600.00\" }
",
    );
    let (_d, path) = fixture_dir(&toml, NO_TXNS_JOURNAL);
    let store = GleanStore::from_dir(&path).unwrap();
    let as_of = NaiveDate::from_ymd_opt(2026, 4, 18).unwrap();
    let progs = store.get_goal_progress(as_of).unwrap();
    let g = find(&progs, "Food");
    assert_eq!(g.pct, dec!(0.75));
    assert_eq!(g.status, GoalStatus::Yellow);
    assert_eq!(g.note.as_deref(), Some("Partially funded"));
}

#[test]
fn monthly_refill_zero_funding_is_red_unfunded_note() {
    let toml = toml_with(
        "[[envelope]]
name = \"Food\"
accounts = [\"expenses:food:groceries\"]
default_monthly = \"0.00\"
rollover = false
goal = { kind = \"monthly_refill\", amount = \"600.00\" }
",
    );
    let (_d, path) = fixture_dir(&toml, NO_TXNS_JOURNAL);
    let store = GleanStore::from_dir(&path).unwrap();
    let as_of = NaiveDate::from_ymd_opt(2026, 4, 18).unwrap();
    let progs = store.get_goal_progress(as_of).unwrap();
    let g = find(&progs, "Food");
    assert_eq!(g.current, Decimal::ZERO);
    assert_eq!(g.pct, Decimal::ZERO);
    assert_eq!(g.status, GoalStatus::Red);
    assert_eq!(g.note.as_deref(), Some("Unfunded"));
}

#[test]
fn monthly_refill_over_funded_is_green_and_pct_clamped() {
    // Allocated 800 vs 600 target → pct 1.0, green, "Funded this month".
    let toml = toml_with(
        "[[envelope]]
name = \"Food\"
accounts = [\"expenses:food:groceries\"]
default_monthly = \"800.00\"
rollover = false
goal = { kind = \"monthly_refill\", amount = \"600.00\" }
",
    );
    let (_d, path) = fixture_dir(&toml, NO_TXNS_JOURNAL);
    let store = GleanStore::from_dir(&path).unwrap();
    let as_of = NaiveDate::from_ymd_opt(2026, 4, 18).unwrap();
    let progs = store.get_goal_progress(as_of).unwrap();
    let g = find(&progs, "Food");
    assert_eq!(g.current, dec!(800.00), "raw allocated amount preserved");
    assert_eq!(g.pct, Decimal::ONE, "pct clamps at 1.0");
    assert_eq!(g.status, GoalStatus::Green);
    assert_eq!(g.note.as_deref(), Some("Funded this month"));
}

#[test]
fn monthly_refill_legacy_monthly_funding_kind_also_accepted() {
    // Some earlier Glean configs used `kind = "monthly_funding"`. The engine
    // still surfaces it as `goal_type = "monthly_refill"` for a consistent
    // UI and docs.
    let toml = toml_with(
        "[[envelope]]
name = \"Food\"
accounts = [\"expenses:food:groceries\"]
default_monthly = \"600.00\"
rollover = false
goal = { kind = \"monthly_funding\", amount = \"600.00\" }
",
    );
    let (_d, path) = fixture_dir(&toml, NO_TXNS_JOURNAL);
    let store = GleanStore::from_dir(&path).unwrap();
    let as_of = NaiveDate::from_ymd_opt(2026, 4, 18).unwrap();
    let progs = store.get_goal_progress(as_of).unwrap();
    let g = find(&progs, "Food");
    assert_eq!(g.goal_type, "monthly_refill",
        "legacy `monthly_funding` kind must surface as `monthly_refill` externally");
    assert_eq!(g.status, GoalStatus::Green);
}

// ── no-goal & empty-list behaviour ──────────────────────────────────────────

#[test]
fn envelope_without_goal_is_not_in_output() {
    let toml = toml_with(
        "[[envelope]]
name = \"WithGoal\"
accounts = [\"expenses:food:groceries\"]
default_monthly = \"500.00\"
rollover = false
goal = { kind = \"target_balance\", amount = \"1000.00\" }

[[envelope]]
name = \"NoGoal\"
accounts = [\"expenses:gifts:christmas\"]
default_monthly = \"100.00\"
rollover = false
",
    );
    let (_d, path) = fixture_dir(&toml, NO_TXNS_JOURNAL);
    let store = GleanStore::from_dir(&path).unwrap();
    let as_of = NaiveDate::from_ymd_opt(2026, 4, 18).unwrap();
    let progs = store.get_goal_progress(as_of).unwrap();
    assert_eq!(progs.len(), 1, "only envelopes with goals appear in output");
    assert_eq!(progs[0].envelope_name, "WithGoal");
}

#[test]
fn empty_envelope_list_returns_empty_vec() {
    let toml = toml_with("");
    let (_d, path) = fixture_dir(&toml, NO_TXNS_JOURNAL);
    let store = GleanStore::from_dir(&path).unwrap();
    let as_of = NaiveDate::from_ymd_opt(2026, 4, 18).unwrap();
    let progs = store.get_goal_progress(as_of).unwrap();
    assert!(progs.is_empty());
}

// ── as_of defaulting & ordering ─────────────────────────────────────────────

#[test]
fn get_goal_progress_none_as_of_defaults_to_today() {
    // We can't pin "today," but we can verify None != error and yields the
    // same number of entries as an explicit date.
    let toml = toml_with(
        "[[envelope]]
name = \"Food\"
accounts = [\"expenses:food:groceries\"]
default_monthly = \"600.00\"
rollover = false
goal = { kind = \"monthly_refill\", amount = \"600.00\" }
",
    );
    let (_d, path) = fixture_dir(&toml, NO_TXNS_JOURNAL);
    let store = GleanStore::from_dir(&path).unwrap();
    let default_progs  = store.get_goal_progress_today().unwrap();
    let explicit_progs = store
        .get_goal_progress(chrono::Local::now().date_naive())
        .unwrap();
    assert_eq!(default_progs.len(), explicit_progs.len());
}

#[test]
fn goal_progress_preserves_envelope_declaration_order() {
    // Three envelopes: Beta, Alpha, Gamma — each has a goal. Output must be
    // Beta, Alpha, Gamma (declaration order, NOT alphabetical).
    let toml = toml_with(
        "[[envelope]]
name = \"Beta\"
accounts = [\"expenses:food:groceries\"]
default_monthly = \"100.00\"
rollover = false
goal = { kind = \"target_balance\", amount = \"100.00\" }

[[envelope]]
name = \"Alpha\"
accounts = [\"expenses:gifts:christmas\"]
default_monthly = \"100.00\"
rollover = false
goal = { kind = \"target_balance\", amount = \"100.00\" }

[[envelope]]
name = \"Gamma\"
accounts = [\"expenses:auto:registration\"]
default_monthly = \"100.00\"
rollover = false
goal = { kind = \"target_balance\", amount = \"100.00\" }
",
    );
    let (_d, path) = fixture_dir(&toml, NO_TXNS_JOURNAL);
    let store = GleanStore::from_dir(&path).unwrap();
    let as_of = NaiveDate::from_ymd_opt(2026, 4, 18).unwrap();
    let progs = store.get_goal_progress(as_of).unwrap();
    let names: Vec<&str> = progs.iter().map(|g| g.envelope_name.as_str()).collect();
    assert_eq!(names, vec!["Beta", "Alpha", "Gamma"]);
}

// ── malformed goal amount → silently skipped (forward-compatible) ───────────

#[test]
fn malformed_goal_amount_is_skipped() {
    // "not-a-number" can't parse as Decimal. Prior `compute_goal_status`
    // returns None on parse error; `compute_goal_progress` must do the
    // same: the envelope simply doesn't appear in the output.
    let toml = toml_with(
        "[[envelope]]
name = \"Bad\"
accounts = [\"expenses:food:groceries\"]
default_monthly = \"100.00\"
rollover = false
goal = { kind = \"target_balance\", amount = \"not-a-number\" }

[[envelope]]
name = \"Good\"
accounts = [\"expenses:gifts:christmas\"]
default_monthly = \"100.00\"
rollover = false
goal = { kind = \"target_balance\", amount = \"100.00\" }
",
    );
    let (_d, path) = fixture_dir(&toml, NO_TXNS_JOURNAL);
    let store = GleanStore::from_dir(&path).unwrap();
    let as_of = NaiveDate::from_ymd_opt(2026, 4, 18).unwrap();
    let progs = store.get_goal_progress(as_of).unwrap();
    let names: Vec<&str> = progs.iter().map(|g| g.envelope_name.as_str()).collect();
    assert_eq!(names, vec!["Good"], "malformed goal amounts are silently dropped");
}

// ── C-13: a `monthly_refill` goal was invisible in `EnvelopeStatus` ──────────

/// `compute_goal_status` matched only `"monthly_funding"`, while
/// `build_goal_progress` accepted `"monthly_refill" | "monthly_funding"` and
/// labelled both `monthly_refill` — the spelling this module's own doc comment
/// calls canonical. A user who followed the documented spelling got `goal: null`
/// on the Budget screen's envelope card and a fully populated entry on the Goals
/// screen: the configured goal silently dropped from one of the two surfaces
/// that show goals. Report `C:C-13`.
#[test]
fn c_13_monthly_refill_spelling_reaches_envelope_status_too() {
    let toml = toml_with(
        "[[envelope]]
name = \"Groceries\"
accounts = [\"expenses:food:groceries\"]
default_monthly = \"600.00\"
rollover = false
goal = { kind = \"monthly_refill\", amount = \"600.00\" }

[[envelope]]
name = \"Dining\"
accounts = [\"expenses:gifts:christmas\"]
default_monthly = \"200.00\"
rollover = false
goal = { kind = \"monthly_funding\", amount = \"200.00\" }

[envelope_allocations.\"2026-04\"]
Groceries = \"600.00\"
Dining = \"200.00\"
",
    );
    let (_d, path) = fixture_dir(&toml, NO_TXNS_JOURNAL);
    let store = GleanStore::from_dir(&path).unwrap();

    let statuses = store.get_envelope_status(2026, 4).unwrap();
    let groceries = statuses.iter().find(|e| e.name == "Groceries").unwrap();
    let dining    = statuses.iter().find(|e| e.name == "Dining").unwrap();

    let g_goal = groceries.goal.as_ref()
        .expect("a `monthly_refill` goal must reach EnvelopeStatus, not just the Goals screen");
    let d_goal = dining.goal.as_ref().expect("the legacy spelling keeps working");

    // Both surfaces emit the same normalised label, whichever spelling the
    // config used — the Goals screen has always reported `monthly_refill`.
    assert_eq!(g_goal.kind, "monthly_refill");
    assert_eq!(d_goal.kind, "monthly_refill", "the legacy spelling is normalised too");
    assert_eq!(g_goal.progress, Decimal::ONE);
    assert!(g_goal.on_track);

    let as_of = NaiveDate::from_ymd_opt(2026, 4, 18).unwrap();
    let progs = store.get_goal_progress(as_of).unwrap();
    assert_eq!(find(&progs, "Groceries").goal_type, "monthly_refill");
    assert_eq!(find(&progs, "Dining").goal_type, "monthly_refill");
}
