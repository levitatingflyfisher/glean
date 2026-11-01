//! Phase 5b — account reconciliation tests.

use chrono::NaiveDate;
use glean_core::error::GleanError;
use glean_core::store::GleanStore;
use rust_decimal::Decimal;
use rust_decimal_macros::dec;
use std::fs;
use tempfile::{tempdir, TempDir};

fn minimal_toml() -> &'static str {
    r#"
[tithing]
base_accounts = ["income:salary"]
exclude_accounts = []
rate = 0.10

[sync]
journal_dir = "."
cache_path = ":memory:"
"#
}

/// Build a journal directory with `glean.toml` + a single `.journal` file at
/// `<dir>/YYYY/MM-month.journal` — matching the layout the reconcile marker
/// writer expects. Returns the TempDir (keep it alive) so tempfile's RAII
/// cleanup doesn't yank the directory out from under the store.
fn scaffold(journal: &str, year: i32, month: u32, month_name: &str) -> TempDir {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), minimal_toml()).unwrap();
    let year_dir = dir.path().join(year.to_string());
    fs::create_dir_all(&year_dir).unwrap();
    let path = year_dir.join(format!("{month:02}-{month_name}.journal"));
    fs::write(&path, journal).unwrap();
    dir
}

// ── compute_journal_balance / get_account_balance ───────────────────────────

#[test]
fn asset_balance_is_positive_sum_of_inflows_minus_outflows() {
    let journal = "2026-03-01 * Paycheck
    ; glean-id: 11111111-1111-4111-a111-111111111111
    assets:checking:chase         $1000.00
    income:salary                -$1000.00

2026-03-05 * Coffee
    ; glean-id: 11111111-1111-4111-a111-111111111112
    expenses:food:coffee             $4.50
    assets:checking:chase           -$4.50
";
    let dir   = scaffold(journal, 2026, 3, "march");
    let store = GleanStore::from_dir(dir.path()).unwrap();
    let bal   = store
        .get_account_balance("assets:checking:chase", NaiveDate::from_ymd_opt(2026, 3, 31).unwrap())
        .unwrap();
    assert_eq!(bal, dec!(995.50));
}

#[test]
fn income_balance_is_negative_per_hledger_convention() {
    let journal = "2026-03-01 * Paycheck
    ; glean-id: 22222222-2222-4222-a222-222222222222
    assets:checking:chase         $5000.00
    income:salary                -$5000.00
";
    let dir   = scaffold(journal, 2026, 3, "march");
    let store = GleanStore::from_dir(dir.path()).unwrap();
    let bal   = store
        .get_account_balance("income:salary", NaiveDate::from_ymd_opt(2026, 3, 31).unwrap())
        .unwrap();
    assert_eq!(bal, dec!(-5000.00));
}

#[test]
fn expense_balance_is_positive_sum_of_postings() {
    let journal = "2026-03-05 * Grocermart
    ; glean-id: 33333333-3333-4333-a333-333333333333
    expenses:food:groceries        $125.50
    liabilities:credit:amex       -$125.50
";
    let dir   = scaffold(journal, 2026, 3, "march");
    let store = GleanStore::from_dir(dir.path()).unwrap();
    let bal   = store
        .get_account_balance("expenses:food:groceries", NaiveDate::from_ymd_opt(2026, 3, 31).unwrap())
        .unwrap();
    assert_eq!(bal, dec!(125.50));
}

#[test]
fn liability_balance_is_negative_when_charges_outweigh_payments() {
    let journal = "2026-03-05 * Grocermart
    ; glean-id: 44444444-4444-4444-a444-444444444444
    expenses:food:groceries        $125.50
    liabilities:credit:amex       -$125.50

2026-03-20 * Card Payment
    ; glean-id: 44444444-4444-4444-a444-444444444445
    liabilities:credit:amex         $50.00
    assets:checking:chase          -$50.00
";
    let dir   = scaffold(journal, 2026, 3, "march");
    let store = GleanStore::from_dir(dir.path()).unwrap();
    let bal   = store
        .get_account_balance("liabilities:credit:amex", NaiveDate::from_ymd_opt(2026, 3, 31).unwrap())
        .unwrap();
    // -125.50 (charge) + 50.00 (payment) = -75.50 (owed)
    assert_eq!(bal, dec!(-75.50));
}

#[test]
fn as_of_before_any_activity_returns_zero() {
    let journal = "2026-03-05 * Grocermart
    ; glean-id: 55555555-5555-4555-a555-555555555555
    expenses:food:groceries        $100.00
    assets:checking:chase         -$100.00
";
    let dir   = scaffold(journal, 2026, 3, "march");
    let store = GleanStore::from_dir(dir.path()).unwrap();
    let bal   = store
        .get_account_balance("assets:checking:chase", NaiveDate::from_ymd_opt(2026, 2, 1).unwrap())
        .unwrap();
    assert_eq!(bal, Decimal::ZERO);
}

// ── reconcile_account: mismatch ─────────────────────────────────────────────

#[test]
fn reconcile_mismatch_returns_validation_error_and_leaves_journal_untouched() {
    let journal = "2026-03-05 * Grocermart
    ; glean-id: 66666666-6666-4666-a666-666666666666
    expenses:food:groceries        $100.00
    assets:checking:chase         -$100.00
";
    let dir    = scaffold(journal, 2026, 3, "march");
    let before = fs::read_to_string(dir.path().join("2026/03-march.journal")).unwrap();

    let mut store = GleanStore::from_dir(dir.path()).unwrap();
    let err = store
        .reconcile_account(
            "assets:checking:chase",
            NaiveDate::from_ymd_opt(2026, 3, 31).unwrap(),
            dec!(-50.00), // journal says -100.00, statement says -50.00
        )
        .unwrap_err();

    match err {
        GleanError::ValidationError(msg) => {
            // Must mention both figures and the account.
            assert!(msg.contains("assets:checking:chase"), "error text: {msg}");
            assert!(msg.contains("-50") || msg.contains("-50.00"), "error text: {msg}");
            assert!(msg.contains("-100") || msg.contains("-100.00"), "error text: {msg}");
        }
        other => panic!("expected ValidationError, got: {other:?}"),
    }

    // Journal file must be byte-for-byte unchanged.
    let after = fs::read_to_string(dir.path().join("2026/03-march.journal")).unwrap();
    assert_eq!(before, after);

    // No marker should have been written into the cache either.
    assert_eq!(store.list_reconciliations("assets:checking:chase").unwrap(), Vec::new());
}

// ── reconcile_account: happy path ───────────────────────────────────────────

#[test]
fn reconcile_match_writes_marker_and_is_picked_up_by_last_reconciliation() {
    let journal = "2026-03-05 * Grocermart
    ; glean-id: 77777777-7777-4777-a777-777777777777
    expenses:food:groceries        $100.00
    assets:checking:chase         -$100.00

2026-03-20 * Paycheck
    ; glean-id: 77777777-7777-4777-a777-777777777778
    assets:checking:chase         $500.00
    income:salary                -$500.00
";
    let dir = scaffold(journal, 2026, 3, "march");

    let mut store = GleanStore::from_dir(dir.path()).unwrap();
    let as_of = NaiveDate::from_ymd_opt(2026, 3, 31).unwrap();
    let result = store
        .reconcile_account("assets:checking:chase", as_of, dec!(400.00))
        .unwrap();

    assert_eq!(result.account, "assets:checking:chase");
    assert_eq!(result.date, as_of);
    assert_eq!(result.balance, dec!(400.00));

    let last = store.last_reconciliation("assets:checking:chase").unwrap();
    let (ld, lb) = last.expect("expected a last reconciliation");
    assert_eq!(ld, as_of);
    assert_eq!(lb, dec!(400.00));
}

#[test]
fn reconcile_zero_balance_account_is_allowed() {
    let journal = "2026-03-10 * New account opened
    ; glean-id: 88888888-8888-4888-a888-888888888888
    assets:savings:ally              $0.00
    assets:checking:chase            $0.00
";
    let dir = scaffold(journal, 2026, 3, "march");

    let mut store = GleanStore::from_dir(dir.path()).unwrap();
    let as_of = NaiveDate::from_ymd_opt(2026, 3, 31).unwrap();
    let result = store
        .reconcile_account("assets:savings:ally", as_of, Decimal::ZERO)
        .unwrap();
    assert_eq!(result.balance, Decimal::ZERO);

    let last = store.last_reconciliation("assets:savings:ally").unwrap();
    assert_eq!(last, Some((as_of, Decimal::ZERO)));
}

// ── round-trip: marker survives parse / rebuild ─────────────────────────────

#[test]
fn marker_round_trips_through_parser_after_rebuild() {
    let journal = "2026-03-10 * Paycheck
    ; glean-id: 99999999-9999-4999-a999-999999999999
    assets:checking:chase         $1250.00
    income:salary                -$1250.00
";
    let dir = scaffold(journal, 2026, 3, "march");

    // First store: write the marker.
    let marker_id;
    {
        let mut store = GleanStore::from_dir(dir.path()).unwrap();
        let as_of = NaiveDate::from_ymd_opt(2026, 3, 31).unwrap();
        let r = store
            .reconcile_account("assets:checking:chase", as_of, dec!(1250.00))
            .unwrap();
        marker_id = r.marker_id;
    }

    // Reopen from scratch → forces a fresh parse + rebuild.
    let store = GleanStore::from_dir(dir.path()).unwrap();
    let last = store.last_reconciliation("assets:checking:chase").unwrap();
    assert_eq!(
        last,
        Some((NaiveDate::from_ymd_opt(2026, 3, 31).unwrap(), dec!(1250.00))),
        "marker must survive a fresh parse"
    );

    // The marker transaction should also appear in the exported set with the
    // same UUID we got back from reconcile_account.
    let all = store.export_transactions(Some(2026), None).unwrap();
    let marker = all.iter().find(|t| t.id == marker_id).expect("marker not found");
    assert_eq!(marker.payee, "Reconciliation");
    assert!(marker.reviewed, "marker should be written with the '*' flag");
}

// ── two successive reconciliations ──────────────────────────────────────────

#[test]
fn unreconciled_since_sums_only_postings_after_the_latest_marker() {
    let journal = "2026-03-01 * Paycheck
    ; glean-id: aaaaaaaa-1111-4111-a111-111111111111
    assets:checking:chase         $1000.00
    income:salary                -$1000.00

2026-03-15 * Coffee
    ; glean-id: aaaaaaaa-1111-4111-a111-111111111112
    expenses:food:coffee             $5.00
    assets:checking:chase           -$5.00
";
    let dir = scaffold(journal, 2026, 3, "march");
    let april_dir = dir.path().join("2026");
    fs::write(
        april_dir.join("04-april.journal"),
        "2026-04-05 * Lunch
    ; glean-id: aaaaaaaa-1111-4111-a111-111111111113
    expenses:food:restaurants       $20.00
    assets:checking:chase          -$20.00

2026-04-10 * Refund
    ; glean-id: aaaaaaaa-1111-4111-a111-111111111114
    assets:checking:chase           $10.00
    expenses:food:restaurants      -$10.00
",
    )
    .unwrap();

    let mut store = GleanStore::from_dir(dir.path()).unwrap();

    // First reconciliation: end of March, balance 995.00.
    store
        .reconcile_account(
            "assets:checking:chase",
            NaiveDate::from_ymd_opt(2026, 3, 31).unwrap(),
            dec!(995.00),
        )
        .unwrap();

    // Second reconciliation: end of April, balance 985.00
    // (995.00 - 20.00 + 10.00).
    store
        .reconcile_account(
            "assets:checking:chase",
            NaiveDate::from_ymd_opt(2026, 4, 30).unwrap(),
            dec!(985.00),
        )
        .unwrap();

    // list_reconciliations should return BOTH markers, chronological.
    let markers = store.list_reconciliations("assets:checking:chase").unwrap();
    assert_eq!(markers.len(), 2, "expected 2 markers, got {markers:?}");
    assert_eq!(markers[0].0, NaiveDate::from_ymd_opt(2026, 3, 31).unwrap());
    assert_eq!(markers[0].1, dec!(995.00));
    assert_eq!(markers[1].0, NaiveDate::from_ymd_opt(2026, 4, 30).unwrap());
    assert_eq!(markers[1].1, dec!(985.00));

    // unreconciled_since should be strictly zero — every posting predates the
    // latest marker (the marker itself is zero-amount and doesn't count).
    let since = store.unreconciled_since("assets:checking:chase").unwrap();
    assert_eq!(since, Decimal::ZERO);

    // Append a posting AFTER the latest marker and re-check.
    fs::write(
        april_dir.join("05-may.journal"),
        "2026-05-02 * Coffee
    ; glean-id: aaaaaaaa-1111-4111-a111-111111111115
    expenses:food:coffee             $3.00
    assets:checking:chase           -$3.00
",
    )
    .unwrap();
    let store2 = GleanStore::from_dir(dir.path()).unwrap();
    let since2 = store2.unreconciled_since("assets:checking:chase").unwrap();
    assert_eq!(since2, dec!(-3.00));
}

#[test]
fn unreconciled_since_with_no_marker_returns_zero() {
    let journal = "2026-03-01 * Paycheck
    ; glean-id: bbbbbbbb-2222-4222-a222-222222222222
    assets:checking:chase         $500.00
    income:salary                -$500.00
";
    let dir = scaffold(journal, 2026, 3, "march");
    let store = GleanStore::from_dir(dir.path()).unwrap();
    let since = store.unreconciled_since("assets:checking:chase").unwrap();
    assert_eq!(since, Decimal::ZERO);
}

// ── future / past as_of dates ──────────────────────────────────────────────

#[test]
fn as_of_in_the_future_works_when_balance_matches() {
    let journal = "2026-03-10 * Paycheck
    ; glean-id: cccccccc-3333-4333-a333-333333333333
    assets:checking:chase         $200.00
    income:salary                -$200.00
";
    let dir = scaffold(journal, 2026, 3, "march");
    let mut store = GleanStore::from_dir(dir.path()).unwrap();
    // as_of far beyond all activity — journal balance is still $200.
    let r = store
        .reconcile_account(
            "assets:checking:chase",
            NaiveDate::from_ymd_opt(2099, 12, 31).unwrap(),
            dec!(200.00),
        )
        .unwrap();
    assert_eq!(r.balance, dec!(200.00));
}

#[test]
fn as_of_in_the_past_only_sums_postings_up_to_that_date() {
    let journal = "2026-03-01 * Paycheck
    ; glean-id: dddddddd-4444-4444-a444-444444444444
    assets:checking:chase         $500.00
    income:salary                -$500.00

2026-03-20 * Coffee
    ; glean-id: dddddddd-4444-4444-a444-444444444445
    expenses:food:coffee             $5.00
    assets:checking:chase           -$5.00
";
    let dir = scaffold(journal, 2026, 3, "march");
    let mut store = GleanStore::from_dir(dir.path()).unwrap();
    // Reconcile mid-month: only the paycheck has landed.
    let r = store
        .reconcile_account(
            "assets:checking:chase",
            NaiveDate::from_ymd_opt(2026, 3, 10).unwrap(),
            dec!(500.00),
        )
        .unwrap();
    assert_eq!(r.balance, dec!(500.00));
}

// ── marker format: writer pads and newlines ────────────────────────────────

#[test]
fn marker_is_written_to_correct_month_file_based_on_as_of() {
    let journal = "2026-03-10 * Paycheck
    ; glean-id: eeeeeeee-5555-4555-a555-555555555555
    assets:checking:chase         $500.00
    income:salary                -$500.00
";
    let dir = scaffold(journal, 2026, 3, "march");

    let mut store = GleanStore::from_dir(dir.path()).unwrap();
    // Reconciliation dated in April must land in April's journal file,
    // not in March's — the writer uses `journal_path_for(year, month)`.
    store
        .reconcile_account(
            "assets:checking:chase",
            NaiveDate::from_ymd_opt(2026, 4, 30).unwrap(),
            dec!(500.00),
        )
        .unwrap();

    let april_path = dir.path().join("2026/04-april.journal");
    assert!(april_path.exists(), "April journal must exist after reconcile");
    let april = fs::read_to_string(&april_path).unwrap();
    assert!(april.contains("Reconciliation"), "marker must be in April file");
    assert!(april.contains("reconciled-balance:500.00"), "balance tag must be in April file: {april}");

    // March file must be byte-for-byte unchanged.
    let march = fs::read_to_string(dir.path().join("2026/03-march.journal")).unwrap();
    assert_eq!(march, journal);
}
