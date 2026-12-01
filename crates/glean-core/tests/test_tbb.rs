//! To Be Budgeted (TBB) — tests for the YNAB-classic "available to assign"
//! figure. Running ledger from the earliest month onward:
//!   TBB(M) = Σ income(earliest..M) − Σ allocations(earliest..M)
//!
//! - Available (green):      available > 0
//! - Budgeted (neutral):     available == 0
//! - OverAllocated (red):    available < 0

use glean_core::analytics::tbb::{compute_to_be_budgeted, TBBState};
use glean_core::models::config::{Envelope, EnvelopeConfig, GleanConfig};
use rust_decimal::Decimal;
use rust_decimal_macros::dec;
use std::collections::HashMap;

// ── helpers ─────────────────────────────────────────────────────────────

/// Build a single-month `EnvelopeConfig` patch for the allocation map from
/// a list of `(month, envelope_name, amount)` triples.
fn envelope_allocations_from(rows: &[(&str, &str, &str)]) -> EnvelopeConfig {
    let mut allocations: HashMap<String, HashMap<String, String>> = HashMap::new();
    for (month, name, amount) in rows {
        allocations
            .entry(month.to_string())
            .or_default()
            .insert(name.to_string(), amount.to_string());
    }
    EnvelopeConfig { allocations }
}

/// Build a minimal GleanConfig with the given envelopes + allocations. The
/// tithing / sync / ui / import / rules sections are stub defaults; TBB
/// only consults `envelopes` + `envelope_allocations`.
fn stub_config(envelopes: Vec<Envelope>, allocs: EnvelopeConfig) -> GleanConfig {
    use glean_core::models::config::{
        CurrencyConfig, ImportConfig, SyncConfig, TithingConfig, VoidConfig,
    };
    GleanConfig {
        tithing: TithingConfig {
            base_accounts: vec![],
            exclude_accounts: vec![],
            rate: dec!(0.10),
            paid_accounts: vec!["expenses:giving:tithing".into()],
        },
        sync: SyncConfig {
            journal_dir: ".".into(),
            cache_path: ":memory:".into(),
            watch: None,
        },
        ui: None,
        import: ImportConfig::default(),
        rules: vec![],
        currency: CurrencyConfig::default(),
        void: VoidConfig::default(),
        envelopes,
        envelope_allocations: allocs,
        recurring: vec![],
        undo: Default::default(),
        paystub: Default::default(),
        spread: Default::default(),
        views: Vec::new(),
        buckets: Default::default(),
        safe_to_spend: Default::default(),
    }
}

fn env(name: &str, default_monthly: &str) -> Envelope {
    Envelope {
        name: name.to_string(),
        accounts: vec![],
        default_monthly: default_monthly.to_string(),
        rollover: false,
        goal: None,
    }
}

/// Helper: income-by-month map.
fn income_map(rows: &[(&str, Decimal)]) -> HashMap<String, Decimal> {
    rows.iter().map(|(m, d)| (m.to_string(), *d)).collect()
}

// ── 1 ────────────────────────────────────────────────────────────────────

#[test]
fn available_when_income_exceeds_allocations_single_month() {
    // Only April exists. $5000 income, $3000 allocated → $2000 available.
    let envelopes = vec![env("Food", "0"), env("Rent", "0")];
    let allocs = envelope_allocations_from(&[
        ("2026-04", "Food", "600.00"),
        ("2026-04", "Rent", "2400.00"),
    ]);
    let config = stub_config(envelopes, allocs);
    let tbb = compute_to_be_budgeted(
        &income_map(&[("2026-04", dec!(5000.00))]),
        &config,
        "2026-04",
    );
    assert_eq!(tbb.month,     "2026-04");
    assert_eq!(tbb.income,    dec!(5000.00));
    assert_eq!(tbb.allocated, dec!(3000.00));
    assert_eq!(tbb.available, dec!(2000.00));
    assert!(matches!(tbb.state, TBBState::Available));
}

// ── 2 ────────────────────────────────────────────────────────────────────

#[test]
fn budgeted_when_income_equals_allocations_single_month() {
    let envelopes = vec![env("Food", "0"), env("Rent", "0")];
    let allocs = envelope_allocations_from(&[
        ("2026-04", "Food", "1000.00"),
        ("2026-04", "Rent", "3000.00"),
    ]);
    let config = stub_config(envelopes, allocs);
    let tbb = compute_to_be_budgeted(
        &income_map(&[("2026-04", dec!(4000.00))]),
        &config,
        "2026-04",
    );
    assert_eq!(tbb.available, Decimal::ZERO);
    assert!(matches!(tbb.state, TBBState::Budgeted));
}

// ── 3 ────────────────────────────────────────────────────────────────────

#[test]
fn over_allocated_when_income_less_than_allocations_single_month() {
    let envelopes = vec![env("Food", "0"), env("Rent", "0")];
    let allocs = envelope_allocations_from(&[
        ("2026-04", "Food", "1500.00"),
        ("2026-04", "Rent", "2500.00"),
    ]);
    let config = stub_config(envelopes, allocs);
    let tbb = compute_to_be_budgeted(
        &income_map(&[("2026-04", dec!(3000.00))]),
        &config,
        "2026-04",
    );
    assert_eq!(tbb.income,    dec!(3000.00));
    assert_eq!(tbb.allocated, dec!(4000.00));
    assert_eq!(tbb.available, dec!(-1000.00));
    assert!(matches!(tbb.state, TBBState::OverAllocated));
}

// ── 4 ────────────────────────────────────────────────────────────────────

#[test]
fn zero_income_zero_allocations_is_budgeted() {
    let config = stub_config(vec![], envelope_allocations_from(&[]));
    let tbb = compute_to_be_budgeted(&income_map(&[]), &config, "2026-04");
    assert_eq!(tbb.income,    Decimal::ZERO);
    assert_eq!(tbb.allocated, Decimal::ZERO);
    assert_eq!(tbb.available, Decimal::ZERO);
    assert!(matches!(tbb.state, TBBState::Budgeted));
}

// ── 5 ────────────────────────────────────────────────────────────────────

#[test]
fn negative_income_month_still_computes_correctly() {
    // Refunds exceeded fresh income: -$100 income, $500 allocated.
    let envelopes = vec![env("Food", "0")];
    let allocs = envelope_allocations_from(&[("2026-04", "Food", "500.00")]);
    let config = stub_config(envelopes, allocs);
    let tbb = compute_to_be_budgeted(
        &income_map(&[("2026-04", dec!(-100.00))]),
        &config,
        "2026-04",
    );
    assert_eq!(tbb.income,    dec!(-100.00));
    assert_eq!(tbb.allocated, dec!(500.00));
    assert_eq!(tbb.available, dec!(-600.00));
    assert!(matches!(tbb.state, TBBState::OverAllocated));
}

// ── CARRYOVER REGRESSION TESTS ──────────────────────────────────────────

// ── CR-1 ─────────────────────────────────────────────────────────────────

#[test]
fn carryover_positive_surplus_single_month() {
    // Jan $1000 income, Jan $800 allocations → Jan TBB = $200 Available.
    let envelopes = vec![env("Food", "0")];
    let allocs = envelope_allocations_from(&[("2026-01", "Food", "800.00")]);
    let config = stub_config(envelopes, allocs);
    let tbb = compute_to_be_budgeted(
        &income_map(&[("2026-01", dec!(1000.00))]),
        &config,
        "2026-01",
    );
    assert_eq!(tbb.income,    dec!(1000.00));
    assert_eq!(tbb.allocated, dec!(800.00));
    assert_eq!(tbb.available, dec!(200.00));
    assert!(matches!(tbb.state, TBBState::Available));
}

// ── CR-2: the headline carryover bug ─────────────────────────────────────

#[test]
fn carryover_surplus_rolls_to_next_month() {
    // Jan $1000 income, Jan $800 allocations (surplus $200).
    // Feb $500 income, Feb $600 allocations.
    // Running: income = $1500, allocations = $1400 → TBB(Feb) = $100 Available.
    // Pre-carryover behavior would have shown Feb alone as -$100 OverAllocated.
    let envelopes = vec![env("Food", "0")];
    let allocs = envelope_allocations_from(&[
        ("2026-01", "Food", "800.00"),
        ("2026-02", "Food", "600.00"),
    ]);
    let config = stub_config(envelopes, allocs);
    let tbb = compute_to_be_budgeted(
        &income_map(&[
            ("2026-01", dec!(1000.00)),
            ("2026-02", dec!(500.00)),
        ]),
        &config,
        "2026-02",
    );
    assert_eq!(tbb.income,    dec!(1500.00), "income is running sum through Feb");
    assert_eq!(tbb.allocated, dec!(1400.00), "allocations is running sum through Feb");
    assert_eq!(tbb.available, dec!(100.00));
    assert!(matches!(tbb.state, TBBState::Available));
}

// ── CR-3 ─────────────────────────────────────────────────────────────────

#[test]
fn carryover_over_allocated_single_month() {
    // Jan $1000 income, Jan $1200 allocations → -$200 OverAllocated.
    let envelopes = vec![env("Food", "0")];
    let allocs = envelope_allocations_from(&[("2026-01", "Food", "1200.00")]);
    let config = stub_config(envelopes, allocs);
    let tbb = compute_to_be_budgeted(
        &income_map(&[("2026-01", dec!(1000.00))]),
        &config,
        "2026-01",
    );
    assert_eq!(tbb.income,    dec!(1000.00));
    assert_eq!(tbb.allocated, dec!(1200.00));
    assert_eq!(tbb.available, dec!(-200.00));
    assert!(matches!(tbb.state, TBBState::OverAllocated));
}

// ── CR-4: over-allocation deficit carries forward ────────────────────────

#[test]
fn carryover_deficit_rolls_to_next_month() {
    // Jan $1000 income, Jan $1200 allocations (deficit -$200).
    // Feb $500 income, Feb $300 allocations.
    // Running: income = $1500, allocations = $1500 → TBB(Feb) = $0 Budgeted.
    // Pre-carryover behavior would have shown Feb alone as +$200 Available.
    let envelopes = vec![env("Food", "0")];
    let allocs = envelope_allocations_from(&[
        ("2026-01", "Food", "1200.00"),
        ("2026-02", "Food", "300.00"),
    ]);
    let config = stub_config(envelopes, allocs);
    let tbb = compute_to_be_budgeted(
        &income_map(&[
            ("2026-01", dec!(1000.00)),
            ("2026-02", dec!(500.00)),
        ]),
        &config,
        "2026-02",
    );
    assert_eq!(tbb.income,    dec!(1500.00));
    assert_eq!(tbb.allocated, dec!(1500.00));
    assert_eq!(tbb.available, Decimal::ZERO);
    assert!(matches!(tbb.state, TBBState::Budgeted),
            "deficit from January must cancel February's surplus, got {:?}", tbb.state);
}

// ── CR-5 ─────────────────────────────────────────────────────────────────

#[test]
fn no_income_no_allocations_is_budgeted_without_panic() {
    let config = stub_config(vec![], envelope_allocations_from(&[]));
    let tbb = compute_to_be_budgeted(&income_map(&[]), &config, "2026-04");
    assert_eq!(tbb.available, Decimal::ZERO);
    assert!(matches!(tbb.state, TBBState::Budgeted));
}

// ── CR-6 ─────────────────────────────────────────────────────────────────

#[test]
fn only_allocations_zero_income_is_over_allocated() {
    // No income at all; allocations exist → negative running TBB, no panic.
    let envelopes = vec![env("Food", "0")];
    let allocs = envelope_allocations_from(&[("2026-04", "Food", "500.00")]);
    let config = stub_config(envelopes, allocs);
    let tbb = compute_to_be_budgeted(&income_map(&[]), &config, "2026-04");
    assert_eq!(tbb.income,    Decimal::ZERO);
    assert_eq!(tbb.allocated, dec!(500.00));
    assert_eq!(tbb.available, dec!(-500.00));
    assert!(matches!(tbb.state, TBBState::OverAllocated));
}

// ── default_monthly fallback in carryover walk ──────────────────────────

#[test]
fn default_monthly_counts_in_running_allocations_when_no_override() {
    // Envelope with $100 default; Jan income $500, no explicit Jan allocation
    // override. Running allocations for Jan = $100 (from default) → TBB = $400.
    let envelopes = vec![env("Food", "100.00")];
    let allocs = envelope_allocations_from(&[]); // no explicit overrides
    let config = stub_config(envelopes, allocs);
    let tbb = compute_to_be_budgeted(
        &income_map(&[("2026-01", dec!(500.00))]),
        &config,
        "2026-01",
    );
    // Earliest month = 2026-01 (income-only). Running alloc = $100.
    assert_eq!(tbb.income,    dec!(500.00));
    assert_eq!(tbb.allocated, dec!(100.00));
    assert_eq!(tbb.available, dec!(400.00));
    assert!(matches!(tbb.state, TBBState::Available));
}

// ── Integration: store-level end-to-end ─────────────────────────────────

use glean_core::store::GleanStore;
use std::fs;
use tempfile::tempdir;

/// Minimal fixture: $5000 salary income in March, Food envelope $600 allocated,
/// Rent envelope $2400 allocated → TBB = 5000 - 3000 = $2000 Available.
#[test]
fn get_to_be_budgeted_end_to_end_against_journal_fixture() {
    let dir = tempdir().unwrap();
    fs::write(
        dir.path().join("glean.toml"),
        r#"
[tithing]
base_accounts = ["income:salary"]
exclude_accounts = []
rate = 0.10

[sync]
journal_dir = "."
cache_path = ":memory:"

[[envelope]]
name = "Food"
accounts = ["expenses:food"]
default_monthly = "600.00"
rollover = false

[[envelope]]
name = "Rent"
accounts = ["expenses:rent"]
default_monthly = "2400.00"
rollover = false

[envelope_allocations."2026-03"]
Food = "600.00"
Rent = "2400.00"
"#,
    ).unwrap();
    fs::write(
        dir.path().join("accounts.journal"),
        "account assets:checking\naccount income:salary\naccount expenses:food\naccount expenses:rent\n",
    ).unwrap();
    fs::write(
        dir.path().join("march.journal"),
        r#"
2026-03-01 * Payroll
    ; glean-id: 10000000-0000-4000-a000-000000000001
    assets:checking     $5000.00
    income:salary      -$5000.00
"#,
    ).unwrap();

    let store = GleanStore::from_dir(dir.path()).unwrap();
    let tbb = store.get_to_be_budgeted("2026-03").unwrap();
    assert_eq!(tbb.income,    dec!(5000.00));
    assert_eq!(tbb.allocated, dec!(3000.00));
    assert_eq!(tbb.available, dec!(2000.00));
    assert!(matches!(tbb.state, TBBState::Available));
}
