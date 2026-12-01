//! End-to-end regression suite pinning the structural invariants for
//! GL-03, GL-04, GL-06, GL-09, GL-10, GL-11, and GL-12.

use chrono::NaiveDate;
use glean_core::journal_rewriter::TransactionEdit;
use glean_core::models::budget_ledger::BUDGET_LEDGER_FILENAME;
use glean_core::scope::{Basis, BasisSurface, Scope};
use glean_core::store::GleanStore;
use rust_decimal_macros::dec;
use std::fs;
use tempfile::tempdir;

#[test]
fn gl03_unbalanced_explicit_transaction_is_rejected() {
    let bad = "\
2026-03-01 * Broken Entry
    expenses:food:groceries   $100.00
    assets:checking           -$50.00
";
    let err = glean_core::parser::journal::parse_journal_str(bad, "bad.journal", "bad.journal")
        .unwrap_err();
    let msg = err.to_string().to_lowercase();
    assert!(msg.contains("balance"), "expected balance error, got: {msg}");
}

#[test]
fn gl03_idless_handwritten_transaction_mutates_and_materializes_glean_id() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), "").unwrap();
    let jpath = dir.path().join("2026").join("03-march.journal");
    fs::create_dir_all(jpath.parent().unwrap()).unwrap();
    fs::write(
        &jpath,
        "\
2026-03-05 ! Corner Market
    expenses:uncategorized    $100.00
    assets:checking          -$100.00
",
    )
    .unwrap();

    let mut store = GleanStore::from_dir(dir.path()).unwrap();
    let tx_id = store.unreviewed_transactions(None, None).unwrap()[0].id;

    store
        .apply_transaction_edits(
            &[TransactionEdit {
                tx_id,
                replace_account: Some((
                    "expenses:uncategorized".to_string(),
                    "expenses:food:groceries".to_string(),
                )),
                set_reviewed: Some(true),
                add_tags: vec!["trip:coast".to_string()],
                remove_tags: Vec::new(),
                set_notes: Some(Some("weekly shop".to_string())),
            }],
            Some("Categorized Corner Market"),
        )
        .unwrap();

    let on_disk = fs::read_to_string(&jpath).unwrap();
    assert!(on_disk.contains(&format!("; glean-id: {tx_id}")), "{on_disk}");
    assert!(on_disk.contains("expenses:food:groceries"), "{on_disk}");
    assert!(on_disk.contains("trip:coast"), "{on_disk}");
    assert!(on_disk.contains("; glean-notes: weekly shop"), "{on_disk}");
    assert!(on_disk.starts_with("2026-03-05 * Corner Market\n"), "{on_disk}");

    // Reload from disk preserves the exact same UUID and edits.
    let reloaded = GleanStore::from_dir(dir.path()).unwrap();
    let tx = reloaded
        .transactions_in_scope(&Scope::everything())
        .unwrap()
        .into_iter()
        .find(|t| t.id == tx_id)
        .unwrap();
    assert!(tx.reviewed);
    assert_eq!(tx.notes.as_deref(), Some("weekly shop"));
    assert!(tx.postings.iter().any(|p| p.account == "expenses:food:groceries"));
}

#[test]
fn gl04_tbb_conserves_cash_and_persists_allocations_to_budget_toml() {
    let dir = tempdir().unwrap();
    let initial_toml = "\
[tithing]
base_accounts = [\"income:salary\"]
exclude_accounts = []
rate = \"0.10\"

[[envelope]]
name = \"Groceries\"
accounts = [\"expenses:food:groceries\"]
default_monthly = \"0.00\"
rollover = true
";
    let toml_path = dir.path().join("glean.toml");
    fs::write(&toml_path, initial_toml).unwrap();
    fs::write(
        dir.path().join("accounts.journal"),
        "account assets:checking\n    ; glean-is-budgeted: true\n",
    )
    .unwrap();
    let jpath = dir.path().join("2026").join("03-march.journal");
    fs::create_dir_all(jpath.parent().unwrap()).unwrap();
    fs::write(
        &jpath,
        "\
2026-03-01 * Opening
    assets:checking           $1000.00
    equity:opening-balances  -$1000.00

2026-03-10 * Market
    expenses:food:groceries    $500.00
    assets:checking           -$500.00
",
    )
    .unwrap();

    let mut store = GleanStore::from_dir(dir.path()).unwrap();
    store
        .set_envelope_allocation(2026, 3, "Groceries", "300.00")
        .unwrap();

    // Allocations live in budget.toml; glean.toml stays byte-identical.
    assert_eq!(fs::read_to_string(&toml_path).unwrap(), initial_toml);
    let budget_text = fs::read_to_string(dir.path().join(BUDGET_LEDGER_FILENAME)).unwrap();
    assert!(budget_text.contains("[allocations.\"2026-03\"]"), "{budget_text}");
    assert!(budget_text.contains("Groceries = \"300.00\""), "{budget_text}");

    // March: cash = 1000 - 500 = 500; Groceries spent 500 against 300 allocated -> -200 overspend.
    // Identity: on_budget_cash (500) = TBB (700) + sum(envelope_available: -200).
    // April: rollover resets negative envelope to 0, deducting the 200 overspend from April TBB -> 500.
    let mar_tbb = store.get_to_be_budgeted("2026-03").unwrap();
    let apr_tbb = store.get_to_be_budgeted("2026-04").unwrap();
    assert_eq!(mar_tbb.available, dec!(700.00));
    assert_eq!(apr_tbb.available, dec!(500.00));
}

#[test]
fn gl06_apply_transaction_edits_is_one_atomic_undo_entry() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), "").unwrap();
    let jpath = dir.path().join("2026").join("03-march.journal");
    fs::create_dir_all(jpath.parent().unwrap()).unwrap();
    let original = "\
2026-03-08 ! Coffee Shop
    ; glean-id: 11111111-1111-4111-8111-111111111111
    expenses:uncategorized    $10.00
    assets:checking          -$10.00
";
    fs::write(&jpath, original).unwrap();

    let mut store = GleanStore::from_dir(dir.path()).unwrap();
    let tx_id: uuid::Uuid = "11111111-1111-4111-8111-111111111111".parse().unwrap();

    store
        .apply_transaction_edits(
            &[TransactionEdit {
                tx_id,
                replace_account: Some((
                    "expenses:uncategorized".to_string(),
                    "expenses:food:coffee".to_string(),
                )),
                set_reviewed: Some(true),
                add_tags: vec!["mood:good".to_string()],
                remove_tags: Vec::new(),
                set_notes: Some(Some("morning".to_string())),
            }],
            Some("Full review edit"),
        )
        .unwrap();

    assert!(store.unreviewed_transactions(None, None).unwrap().is_empty());
    // One undo reverses all four edits at once.
    store.undo(None).unwrap();
    assert_eq!(fs::read_to_string(&jpath).unwrap(), original);
    assert_eq!(store.unreviewed_transactions(None, None).unwrap().len(), 1);
}

#[test]
fn gl09_batches_derived_from_journals_with_no_jsonl_sidecar() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), "").unwrap();
    let jpath = dir.path().join("2026").join("03-march.journal");
    fs::create_dir_all(jpath.parent().unwrap()).unwrap();
    fs::write(
        &jpath,
        "\
2026-03-02 ! Imported Row
    ; glean-id: 22222222-2222-4222-8222-222222222222
    ; glean-import-batch: batch-alpha
    ; glean-import-source: chase-checking-csv
    ; glean-import-file: statement.csv
    expenses:food:groceries   $100.00
    assets:checking          -$100.00
",
    )
    .unwrap();

    let mut store = GleanStore::from_dir(dir.path()).unwrap();
    assert!(!dir.path().join(".glean/import_batches.jsonl").exists());
    let batches = store.list_recent_import_batches(10).unwrap();
    assert_eq!(batches.len(), 1);
    assert_eq!(batches[0].batch_id, "batch-alpha");
    assert_eq!(batches[0].tx_count, 1);

    let removed = store.remove_import_batch("batch-alpha").unwrap();
    assert_eq!(removed.tx_removed, 1);
    assert!(store.list_recent_import_batches(10).unwrap().is_empty());
    assert!(!dir.path().join(".glean/import_batches.jsonl").exists());

    // Undo restores the removed batch cleanly.
    store.undo(None).unwrap();
    assert_eq!(store.list_recent_import_batches(10).unwrap().len(), 1);
}

#[test]
fn gl10_reconcile_writes_native_balance_assertion_and_reads_legacy_fallback() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), "").unwrap();
    fs::write(dir.path().join("accounts.journal"), "account assets:checking\n").unwrap();
    let jpath = dir.path().join("2026").join("03-march.journal");
    fs::create_dir_all(jpath.parent().unwrap()).unwrap();
    fs::write(
        &jpath,
        "\
2026-03-01 * Opening
    assets:checking          $500.00
    equity:opening-balances  -$500.00

2026-03-02 * Reconciliation
    assets:checking            $0.00  ; reconciled-balance:500.00
",
    )
    .unwrap();

    let mut store = GleanStore::from_dir(dir.path()).unwrap();
    // Legacy `; reconciled-balance:` marker is still visible.
    let before = store.list_reconciliations("assets:checking").unwrap();
    assert_eq!(before.len(), 1);
    assert_eq!(before[0].1, dec!(500.00));

    // New reconciliation writes native hledger `$0.00 = $500.00` assertion.
    store
        .reconcile_account(
            "assets:checking",
            NaiveDate::from_ymd_opt(2026, 3, 31).unwrap(),
            dec!(500.00),
        )
        .unwrap();
    let disk = fs::read_to_string(&jpath).unwrap();
    assert!(disk.contains("$0.00 = $500.00"), "{disk}");
    let after = store.list_reconciliations("assets:checking").unwrap();
    assert_eq!(after.len(), 2);
    assert!(after.contains(&(NaiveDate::from_ymd_opt(2026, 3, 31).unwrap(), dec!(500.00))));
}

#[test]
fn gl11_dashboard_summary_is_coherent_across_sections() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), "").unwrap();
    let jpath = dir.path().join("2026").join("03-march.journal");
    fs::create_dir_all(jpath.parent().unwrap()).unwrap();
    fs::write(
        &jpath,
        "\
2026-03-01 * Salary
    assets:checking          $4000.00
    income:salary           -$4000.00

2026-03-05 * Groceries
    expenses:food:groceries   $500.00
    assets:checking          -$500.00
",
    )
    .unwrap();

    let store = GleanStore::from_dir(dir.path()).unwrap();
    let summary = store.dashboard_summary(2026, Some(3), &Scope::default()).unwrap();
    assert_eq!(summary.five_numbers.total_income, dec!(4000.00));
    assert_eq!(summary.five_numbers.total_expenses, dec!(500.00));
    let cat_sum: rust_decimal::Decimal = summary.categories.iter().map(|(_, a)| *a).sum();
    assert_eq!(cat_sum, summary.five_numbers.total_expenses);
}

#[test]
fn gl12_shared_category_leg_and_basis_surface_policy() {
    let tx = glean_core::parser::journal::parse_journal_str(
        "\
2026-03-05 * Market
    assets:checking          -$100.00
    expenses:food:groceries   $100.00
",
        "t.journal",
        "t.journal",
    )
    .unwrap()
    .pop()
    .unwrap();

    assert_eq!(
        tx.primary_category_leg().map(|p| p.account.as_str()),
        Some("expenses:food:groceries")
    );
    assert_eq!(
        BasisSurface::Envelopes.fixed_policy().and_then(|p| p.fixed_basis),
        Some(Basis::Paid)
    );
    assert_eq!(BasisSurface::Flows.fixed_policy(), None);
}
