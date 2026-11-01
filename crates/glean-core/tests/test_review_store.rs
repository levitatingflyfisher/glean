use glean_core::store::GleanStore;
use std::fs;
use tempfile::tempdir;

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

const PENDING_JOURNAL: &str = "2026-03-05 ! Grocermart Wholesale
    ; glean-id: 11111111-1111-4111-b111-111111111111
    expenses:uncategorized               $125.50
    liabilities:credit:chase-sapphire  -$125.50
";

#[test]
fn unreviewed_returns_pending_transactions() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), minimal_toml()).unwrap();
    fs::write(dir.path().join("march.journal"), PENDING_JOURNAL).unwrap();

    let store = GleanStore::from_dir(dir.path()).unwrap();
    let txs = store.unreviewed_transactions(None, None).unwrap();
    assert_eq!(txs.len(), 1);
    assert_eq!(txs[0].payee, "Grocermart Wholesale");
    assert!(!txs[0].reviewed);
}

#[test]
fn unreviewed_year_filter_excludes_other_years() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), minimal_toml()).unwrap();
    fs::write(dir.path().join("march.journal"), PENDING_JOURNAL).unwrap();

    let store = GleanStore::from_dir(dir.path()).unwrap();
    let txs_2025 = store.unreviewed_transactions(Some(2025), None).unwrap();
    assert_eq!(txs_2025.len(), 0, "year filter must exclude transactions from other years");
    let txs_2026 = store.unreviewed_transactions(Some(2026), None).unwrap();
    assert_eq!(txs_2026.len(), 1);
}

#[test]
fn unreviewed_month_filter_excludes_other_months() {
    let jan_journal = "2026-01-10 ! Grocery Store
    ; glean-id: 22222222-2222-4222-b222-222222222222
    expenses:uncategorized               $45.00
    liabilities:credit:chase-sapphire  -$45.00
";
    let mar_journal = "2026-03-15 ! Coffee Shop
    ; glean-id: 33333333-3333-4333-b333-333333333333
    expenses:uncategorized               $10.00
    liabilities:credit:chase-sapphire  -$10.00
";
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), minimal_toml()).unwrap();
    fs::write(dir.path().join("january.journal"), jan_journal).unwrap();
    fs::write(dir.path().join("march.journal"), mar_journal).unwrap();

    let store = GleanStore::from_dir(dir.path()).unwrap();
    let txs_jan = store.unreviewed_transactions(Some(2026), Some(1)).unwrap();
    assert_eq!(txs_jan.len(), 1, "month filter must return only January transaction");
    assert_eq!(txs_jan[0].payee, "Grocery Store");

    let txs_mar = store.unreviewed_transactions(Some(2026), Some(3)).unwrap();
    assert_eq!(txs_mar.len(), 1, "month filter must return only March transaction");
    assert_eq!(txs_mar[0].payee, "Coffee Shop");
}

#[test]
fn mark_reviewed_updates_journal_file() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), minimal_toml()).unwrap();
    let journal_path = dir.path().join("march.journal");
    fs::write(&journal_path, PENDING_JOURNAL).unwrap();

    let mut store = GleanStore::from_dir(dir.path()).unwrap();
    let tx_id: uuid::Uuid = "11111111-1111-4111-b111-111111111111".parse().unwrap();
    store.mark_reviewed(tx_id).unwrap();

    let content = fs::read_to_string(&journal_path).unwrap();
    assert!(content.contains("2026-03-05 * Grocermart Wholesale"), "flag must be * after review");
    assert!(!content.contains("2026-03-05 ! Grocermart Wholesale"), "! flag must be gone");
}

#[test]
fn mark_reviewed_updates_sqlite_so_unreviewed_returns_empty() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), minimal_toml()).unwrap();
    fs::write(dir.path().join("march.journal"), PENDING_JOURNAL).unwrap();

    let mut store = GleanStore::from_dir(dir.path()).unwrap();
    let tx_id: uuid::Uuid = "11111111-1111-4111-b111-111111111111".parse().unwrap();
    store.mark_reviewed(tx_id).unwrap();

    let remaining = store.unreviewed_transactions(None, None).unwrap();
    assert_eq!(remaining.len(), 0);
}

#[test]
fn recategorize_posting_updates_journal_file() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), minimal_toml()).unwrap();
    let journal_path = dir.path().join("march.journal");
    fs::write(&journal_path, PENDING_JOURNAL).unwrap();

    let mut store = GleanStore::from_dir(dir.path()).unwrap();
    let tx_id: uuid::Uuid = "11111111-1111-4111-b111-111111111111".parse().unwrap();
    store
        .recategorize_posting(tx_id, "expenses:uncategorized", "expenses:food:groceries")
        .unwrap();

    let content = fs::read_to_string(&journal_path).unwrap();
    assert!(content.contains("expenses:food:groceries"));
    assert!(!content.contains("expenses:uncategorized"));
    assert!(content.contains("$125.50"), "amount must be preserved");
}

#[test]
fn recategorize_posting_updates_sqlite() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), minimal_toml()).unwrap();
    fs::write(dir.path().join("march.journal"), PENDING_JOURNAL).unwrap();

    let mut store = GleanStore::from_dir(dir.path()).unwrap();
    let tx_id: uuid::Uuid = "11111111-1111-4111-b111-111111111111".parse().unwrap();
    store
        .recategorize_posting(tx_id, "expenses:uncategorized", "expenses:food:groceries")
        .unwrap();

    let txs = store.unreviewed_transactions(None, None).unwrap();
    assert_eq!(txs.len(), 1);
    let posting = txs[0]
        .postings
        .iter()
        .find(|p| p.account == "expenses:food:groceries");
    assert!(posting.is_some(), "SQLite posting must reflect new account");
}

// ── bulk recategorize (search-results → one category) ───────────────────────

const TWO_PENDING: &str = "2026-03-05 ! Grocermart Wholesale
    ; glean-id: 11111111-1111-4111-b111-111111111111
    expenses:uncategorized               $125.50
    liabilities:credit:chase-sapphire  -$125.50

2026-03-06 ! Grocermart Gas
    ; glean-id: 44444444-4444-4444-b444-444444444444
    expenses:uncategorized               $50.00
    liabilities:credit:chase-sapphire  -$50.00
";

#[test]
fn recategorize_many_moves_all_matching_offsets() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), minimal_toml()).unwrap();
    let journal_path = dir.path().join("march.journal");
    fs::write(&journal_path, TWO_PENDING).unwrap();

    let mut store = GleanStore::from_dir(dir.path()).unwrap();
    let id1: uuid::Uuid = "11111111-1111-4111-b111-111111111111".parse().unwrap();
    let id2: uuid::Uuid = "44444444-4444-4444-b444-444444444444".parse().unwrap();

    let n = store.recategorize_many(&[id1, id2], "expenses:food:groceries").unwrap();
    assert_eq!(n.recategorized, 2, "both offsets recategorized");
    assert_eq!(n.skipped_splits, 0);

    let content = fs::read_to_string(&journal_path).unwrap();
    assert!(!content.contains("expenses:uncategorized"), "both offsets moved off uncategorized");
    assert_eq!(content.matches("expenses:food:groceries").count(), 2);
    assert!(content.contains("$125.50") && content.contains("$50.00"), "amounts preserved");
    // Categorizing also marks reviewed: no pending (!) flags should remain.
    assert!(!content.contains(" ! Grocermart"), "recategorized txns are marked reviewed (✓), not pending (!)");
    assert_eq!(store.unreviewed_transactions(None, None).unwrap().len(), 0);
}

#[test]
fn recategorize_many_skips_already_on_target() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), minimal_toml()).unwrap();
    fs::write(dir.path().join("march.journal"), TWO_PENDING).unwrap();
    let mut store = GleanStore::from_dir(dir.path()).unwrap();
    let id1: uuid::Uuid = "11111111-1111-4111-b111-111111111111".parse().unwrap();
    store.recategorize_posting(id1, "expenses:uncategorized", "expenses:food:groceries").unwrap();
    let n = store.recategorize_many(&[id1], "expenses:food:groceries").unwrap();
    assert_eq!(n.recategorized, 0, "already on target is a no-op");
}

const SPLIT_JOURNAL: &str = "2026-03-07 ! Dimestore Run
    ; glean-id: 55555555-5555-4555-b555-555555555555
    expenses:food:groceries              $30.00
    expenses:household                   $20.00
    liabilities:credit:chase-sapphire  -$50.00
";

#[test]
fn recategorize_many_skips_splits_without_mangling() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), minimal_toml()).unwrap();
    let journal_path = dir.path().join("march.journal");
    fs::write(&journal_path, SPLIT_JOURNAL).unwrap();
    let mut store = GleanStore::from_dir(dir.path()).unwrap();
    let split_id: uuid::Uuid = "55555555-5555-4555-b555-555555555555".parse().unwrap();

    let n = store.recategorize_many(&[split_id], "expenses:shopping").unwrap();
    assert_eq!(n.recategorized, 0, "a split must not be recategorized");
    assert_eq!(n.skipped_splits, 1, "the split is reported as skipped");

    // Both original legs untouched — no half-mangle.
    let content = fs::read_to_string(&journal_path).unwrap();
    assert!(content.contains("expenses:food:groceries"));
    assert!(content.contains("expenses:household"));
    assert!(!content.contains("expenses:shopping"));
}

#[test]
fn matches_query_searches_payee_account_amount() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), minimal_toml()).unwrap();
    fs::write(dir.path().join("march.journal"), PENDING_JOURNAL).unwrap();
    let store = GleanStore::from_dir(dir.path()).unwrap();
    let txs = store.unreviewed_transactions(None, None).unwrap();
    let tx = &txs[0]; // Grocermart Wholesale / expenses:uncategorized / 125.50

    assert!(tx.matches_query("grocermart"),        "payee (case-insensitive)");
    assert!(tx.matches_query("UNCATEGORIZED"), "account");
    assert!(tx.matches_query("125.50"),        "amount");
    assert!(tx.matches_query(""),              "empty matches all");
    assert!(!tx.matches_query("zzz-nope"),     "non-match");
}
