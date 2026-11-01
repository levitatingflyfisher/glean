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

/// Write a balance-sheet-only journal entry (no income/expense postings).
fn write_bs_journal(dir: &std::path::Path, filename: &str, entries: &str) {
    fs::write(dir.join(filename), entries).unwrap();
}

// ── detect_transfers ────────────────────────────────────────────────────────

#[test]
fn detects_pair_same_amount_adjacent_days() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), minimal_toml()).unwrap();

    write_bs_journal(
        dir.path(),
        "march.journal",
        "2026-03-01 ! CC Payment (checking side)
    ; glean-id: aaaaaaaa-aaaa-4aaa-aaaa-aaaaaaaaaaaa
    liabilities:credit:chase-sapphire  $500.00
    assets:checking:chase             -$500.00

2026-03-01 ! CC Payment (sapphire side)
    ; glean-id: bbbbbbbb-bbbb-4bbb-bbbb-bbbbbbbbbbbb
    liabilities:credit:chase-sapphire  $500.00
    assets:checking:chase             -$500.00
",
    );

    let store = GleanStore::from_dir(dir.path()).unwrap();
    let pairs = store.detect_transfers(2026).unwrap();
    assert_eq!(pairs.len(), 1);
    assert_eq!(pairs[0].amount, rust_decimal_macros::dec!(500.00));
}

#[test]
fn detects_pair_within_one_day() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), minimal_toml()).unwrap();
    write_bs_journal(
        dir.path(),
        "march.journal",
        "2026-03-01 ! Transfer A
    ; glean-id: aaaaaaaa-aaaa-4aaa-aaaa-aaaaaaaaaaaa
    assets:savings:chase    $200.00
    assets:checking:chase  -$200.00

2026-03-02 ! Transfer B
    ; glean-id: bbbbbbbb-bbbb-4bbb-bbbb-bbbbbbbbbbbb
    assets:savings:chase    $200.00
    assets:checking:chase  -$200.00
",
    );
    let store = GleanStore::from_dir(dir.path()).unwrap();
    let pairs = store.detect_transfers(2026).unwrap();
    assert_eq!(pairs.len(), 1);
}

#[test]
fn does_not_pair_transactions_with_income_or_expense_postings() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), minimal_toml()).unwrap();
    write_bs_journal(
        dir.path(),
        "march.journal",
        "2026-03-01 ! Grocermart
    ; glean-id: aaaaaaaa-aaaa-4aaa-aaaa-aaaaaaaaaaaa
    expenses:uncategorized               $125.50
    liabilities:credit:chase-sapphire  -$125.50

2026-03-01 ! Grocermart2
    ; glean-id: bbbbbbbb-bbbb-4bbb-bbbb-bbbbbbbbbbbb
    expenses:uncategorized               $125.50
    liabilities:credit:chase-sapphire  -$125.50
",
    );
    let store = GleanStore::from_dir(dir.path()).unwrap();
    let pairs = store.detect_transfers(2026).unwrap();
    assert_eq!(pairs.len(), 0, "transactions with expenses: must not be transfer candidates");
}

#[test]
fn does_not_pair_amount_mismatch() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), minimal_toml()).unwrap();
    write_bs_journal(
        dir.path(),
        "march.journal",
        "2026-03-01 ! Transfer A
    ; glean-id: aaaaaaaa-aaaa-4aaa-aaaa-aaaaaaaaaaaa
    assets:savings:chase    $200.00
    assets:checking:chase  -$200.00

2026-03-01 ! Transfer B
    ; glean-id: bbbbbbbb-bbbb-4bbb-bbbb-bbbbbbbbbbbb
    assets:savings:chase    $300.00
    assets:checking:chase  -$300.00
",
    );
    let store = GleanStore::from_dir(dir.path()).unwrap();
    let pairs = store.detect_transfers(2026).unwrap();
    assert_eq!(pairs.len(), 0);
}

#[test]
fn does_not_pair_transactions_more_than_one_day_apart() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), minimal_toml()).unwrap();
    write_bs_journal(
        dir.path(),
        "march.journal",
        "2026-03-01 ! Transfer A
    ; glean-id: aaaaaaaa-aaaa-4aaa-aaaa-aaaaaaaaaaaa
    assets:savings:chase    $200.00
    assets:checking:chase  -$200.00

2026-03-05 ! Transfer B
    ; glean-id: bbbbbbbb-bbbb-4bbb-bbbb-bbbbbbbbbbbb
    assets:savings:chase    $200.00
    assets:checking:chase  -$200.00
",
    );
    let store = GleanStore::from_dir(dir.path()).unwrap();
    let pairs = store.detect_transfers(2026).unwrap();
    assert_eq!(pairs.len(), 0);
}

#[test]
fn skips_already_linked_transactions() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), minimal_toml()).unwrap();
    write_bs_journal(
        dir.path(),
        "march.journal",
        "2026-03-01 ! Already linked
    ; glean-id: aaaaaaaa-aaaa-4aaa-aaaa-aaaaaaaaaaaa
    ; glean-transfer-pair: cccccccc-cccc-4ccc-cccc-cccccccccccc
    assets:savings:chase    $500.00
    assets:checking:chase  -$500.00

2026-03-01 ! Also linked
    ; glean-id: bbbbbbbb-bbbb-4bbb-bbbb-bbbbbbbbbbbb
    ; glean-transfer-pair: cccccccc-cccc-4ccc-cccc-cccccccccccc
    assets:savings:chase    $500.00
    assets:checking:chase  -$500.00
",
    );
    let store = GleanStore::from_dir(dir.path()).unwrap();
    let pairs = store.detect_transfers(2026).unwrap();
    assert_eq!(pairs.len(), 0, "already-linked transactions must be excluded");
}

// ── link_transfer ───────────────────────────────────────────────────────────

#[test]
fn link_transfer_writes_pair_comment_to_journal_files() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), minimal_toml()).unwrap();

    let journal_path = dir.path().join("march.journal");
    fs::write(
        &journal_path,
        "2026-03-01 ! CC Payment A
    ; glean-id: aaaaaaaa-aaaa-4aaa-aaaa-aaaaaaaaaaaa
    liabilities:credit:chase-sapphire  $500.00
    assets:checking:chase             -$500.00

2026-03-01 ! CC Payment B
    ; glean-id: bbbbbbbb-bbbb-4bbb-bbbb-bbbbbbbbbbbb
    liabilities:credit:chase-sapphire  $500.00
    assets:checking:chase             -$500.00
",
    )
    .unwrap();

    let mut store = GleanStore::from_dir(dir.path()).unwrap();

    let tx_a: uuid::Uuid = "aaaaaaaa-aaaa-4aaa-aaaa-aaaaaaaaaaaa".parse().unwrap();
    let tx_b: uuid::Uuid = "bbbbbbbb-bbbb-4bbb-bbbb-bbbbbbbbbbbb".parse().unwrap();
    store.link_transfer(tx_a, tx_b).unwrap();

    let content = fs::read_to_string(&journal_path).unwrap();
    let occurrences = content.matches("glean-transfer-pair").count();
    assert_eq!(occurrences, 2, "both transactions must have glean-transfer-pair");
}

#[test]
fn link_transfer_makes_pair_invisible_to_detect_again() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), minimal_toml()).unwrap();
    let journal_path = dir.path().join("march.journal");
    fs::write(
        &journal_path,
        "2026-03-01 ! CC Payment A
    ; glean-id: aaaaaaaa-aaaa-4aaa-aaaa-aaaaaaaaaaaa
    liabilities:credit:chase-sapphire  $500.00
    assets:checking:chase             -$500.00

2026-03-01 ! CC Payment B
    ; glean-id: bbbbbbbb-bbbb-4bbb-bbbb-bbbbbbbbbbbb
    liabilities:credit:chase-sapphire  $500.00
    assets:checking:chase             -$500.00
",
    )
    .unwrap();

    let mut store = GleanStore::from_dir(dir.path()).unwrap();
    let tx_a: uuid::Uuid = "aaaaaaaa-aaaa-4aaa-aaaa-aaaaaaaaaaaa".parse().unwrap();
    let tx_b: uuid::Uuid = "bbbbbbbb-bbbb-4bbb-bbbb-bbbbbbbbbbbb".parse().unwrap();
    store.link_transfer(tx_a, tx_b).unwrap();

    // After linking, detect_transfers should return empty (SQLite was also updated)
    let pairs_after = store.detect_transfers(2026).unwrap();
    assert_eq!(pairs_after.len(), 0, "linked transactions must not appear in detect_transfers again");
}

#[test]
fn link_transfer_returns_error_for_unknown_uuid() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), minimal_toml()).unwrap();
    // Empty journal dir — no transactions

    let mut store = GleanStore::from_dir(dir.path()).unwrap();
    let nonexistent: uuid::Uuid = "ffffffff-ffff-4fff-bfff-ffffffffffff".parse().unwrap();
    let other: uuid::Uuid = "eeeeeeee-eeee-4eee-beee-eeeeeeeeeeee".parse().unwrap();

    assert!(
        store.link_transfer(nonexistent, other).is_err(),
        "linking non-existent transactions must return an error"
    );
}
