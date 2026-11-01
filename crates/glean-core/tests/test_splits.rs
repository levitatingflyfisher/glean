//! Tests for transaction splits (multi-posting categorization).
//!
//! A split replaces the single `expenses:uncategorized` (or `income:uncategorized`)
//! offset posting of a pending (`!`) imported transaction with N category postings,
//! preserving the other side's posting(s) byte-for-byte and flipping the flag to `*`.

use glean_core::error::GleanError;
use glean_core::models::split::SplitAllocation;
use glean_core::store::GleanStore;
use rust_decimal::Decimal;
use std::fs;
use std::str::FromStr;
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

const EXPENSE_PENDING_JOURNAL: &str = "2026-04-15 ! Grocermart
    ; glean-id: 8e3c0000-0000-4000-a000-000000000001
    ; glean-import-source: chase-checking
    expenses:uncategorized                       $200.00
    assets:checking:chase                        -$200.00
";

const INCOME_PENDING_JOURNAL: &str = "2026-04-10 ! Acme Payroll
    ; glean-id: 8e3c0000-0000-4000-a000-000000000002
    ; glean-import-source: chase-checking
    assets:checking:chase                        $5000.00
    income:uncategorized                         -$5000.00
";

fn split(account: &str, amount: &str) -> SplitAllocation {
    SplitAllocation {
        account: account.to_string(),
        amount:  Decimal::from_str(amount).unwrap(),
        tags:    vec![],
    }
}

fn split_tagged(account: &str, amount: &str, tags: &[&str]) -> SplitAllocation {
    SplitAllocation {
        account: account.to_string(),
        amount:  Decimal::from_str(amount).unwrap(),
        tags:    tags.iter().map(|s| s.to_string()).collect(),
    }
}

// ── Core behavior ─────────────────────────────────────────────────────────────

#[test]
fn split_two_ways_replaces_uncategorized_with_two_postings() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), minimal_toml()).unwrap();
    let journal_path = dir.path().join("march.journal");
    fs::write(&journal_path, EXPENSE_PENDING_JOURNAL).unwrap();

    let mut store = GleanStore::from_dir(dir.path()).unwrap();
    let tx_id: uuid::Uuid = "8e3c0000-0000-4000-a000-000000000001".parse().unwrap();

    store
        .split_transaction(
            &tx_id.to_string(),
            vec![
                split("expenses:food:groceries", "120.00"),
                split("expenses:household",      "80.00"),
            ],
        )
        .unwrap();

    let content = fs::read_to_string(&journal_path).unwrap();
    // Both new accounts appear
    assert!(content.contains("expenses:food:groceries"),
            "file must contain groceries account:\n{content}");
    assert!(content.contains("expenses:household"),
            "file must contain household account:\n{content}");
    // Uncategorized is gone
    assert!(!content.contains("expenses:uncategorized"),
            "uncategorized offset must be removed:\n{content}");
    // Source posting (asset) is preserved
    assert!(content.contains("assets:checking:chase"));
    assert!(content.contains("-$200.00"));
    // Each split amount appears
    assert!(content.contains("$120.00"));
    assert!(content.contains("$80.00"));

    // SQLite reflects the new postings
    let txs = store.export_transactions(Some(2026), None).unwrap();
    let tx = txs.iter().find(|t| t.id == tx_id).expect("tx still present");
    assert_eq!(tx.postings.len(), 3,
               "expected 3 postings (2 splits + 1 source); got {}",
               tx.postings.len());
    assert!(tx.postings.iter().any(|p| p.account == "expenses:food:groceries"));
    assert!(tx.postings.iter().any(|p| p.account == "expenses:household"));
    assert!(tx.postings.iter().any(|p| p.account == "assets:checking:chase"));
}

#[test]
fn split_three_ways_produces_three_postings() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), minimal_toml()).unwrap();
    let journal_path = dir.path().join("march.journal");
    fs::write(&journal_path, EXPENSE_PENDING_JOURNAL).unwrap();

    let mut store = GleanStore::from_dir(dir.path()).unwrap();
    let tx_id: uuid::Uuid = "8e3c0000-0000-4000-a000-000000000001".parse().unwrap();

    store
        .split_transaction(
            &tx_id.to_string(),
            vec![
                split("expenses:food:groceries", "100.00"),
                split("expenses:household",      "60.00"),
                split("expenses:pharmacy",       "40.00"),
            ],
        )
        .unwrap();

    let txs = store.export_transactions(Some(2026), None).unwrap();
    let tx = txs.iter().find(|t| t.id == tx_id).expect("tx still present");
    assert_eq!(tx.postings.len(), 4,
               "expected 4 postings (3 splits + 1 source); got {}",
               tx.postings.len());
    assert!(tx.postings.iter().any(|p| p.account == "expenses:food:groceries"
        && p.amount == Decimal::from_str("100.00").unwrap()));
    assert!(tx.postings.iter().any(|p| p.account == "expenses:household"
        && p.amount == Decimal::from_str("60.00").unwrap()));
    assert!(tx.postings.iter().any(|p| p.account == "expenses:pharmacy"
        && p.amount == Decimal::from_str("40.00").unwrap()));
}

#[test]
fn split_changes_flag_from_pending_to_reviewed() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), minimal_toml()).unwrap();
    let journal_path = dir.path().join("march.journal");
    fs::write(&journal_path, EXPENSE_PENDING_JOURNAL).unwrap();

    let mut store = GleanStore::from_dir(dir.path()).unwrap();
    let tx_id: uuid::Uuid = "8e3c0000-0000-4000-a000-000000000001".parse().unwrap();

    store
        .split_transaction(
            &tx_id.to_string(),
            vec![
                split("expenses:food:groceries", "120.00"),
                split("expenses:household",      "80.00"),
            ],
        )
        .unwrap();

    let content = fs::read_to_string(&journal_path).unwrap();
    assert!(content.contains("2026-04-15 * Grocermart"),
            "header must have * after split:\n{content}");
    assert!(!content.contains("2026-04-15 ! Grocermart"),
            "! flag must be gone:\n{content}");

    // And SQLite reflects the reviewed state — no longer in unreviewed list
    let unreviewed = store.unreviewed_transactions(None, None).unwrap();
    assert!(unreviewed.iter().all(|t| t.id != tx_id),
            "split transaction must no longer be unreviewed");
}

#[test]
fn split_preserves_glean_id_and_import_tags() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), minimal_toml()).unwrap();
    let journal_path = dir.path().join("march.journal");
    fs::write(&journal_path, EXPENSE_PENDING_JOURNAL).unwrap();

    let mut store = GleanStore::from_dir(dir.path()).unwrap();
    let tx_id: uuid::Uuid = "8e3c0000-0000-4000-a000-000000000001".parse().unwrap();

    store
        .split_transaction(
            &tx_id.to_string(),
            vec![
                split("expenses:food:groceries", "120.00"),
                split("expenses:household",      "80.00"),
            ],
        )
        .unwrap();

    let content = fs::read_to_string(&journal_path).unwrap();
    assert!(
        content.contains("; glean-id: 8e3c0000-0000-4000-a000-000000000001"),
        "glean-id tag must survive split:\n{content}",
    );
    assert!(
        content.contains("; glean-import-source: chase-checking"),
        "glean-import-source must survive split:\n{content}",
    );
}

#[test]
fn split_validation_fails_if_sum_does_not_match_total() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), minimal_toml()).unwrap();
    let journal_path = dir.path().join("march.journal");
    fs::write(&journal_path, EXPENSE_PENDING_JOURNAL).unwrap();

    let mut store = GleanStore::from_dir(dir.path()).unwrap();
    let tx_id: uuid::Uuid = "8e3c0000-0000-4000-a000-000000000001".parse().unwrap();

    // Sum is 150 but total is 200 — must be rejected
    let err = store
        .split_transaction(
            &tx_id.to_string(),
            vec![
                split("expenses:food:groceries", "100.00"),
                split("expenses:household",      "50.00"),
            ],
        )
        .unwrap_err();

    match err {
        GleanError::ValidationError(_) => (),
        other => panic!("expected ValidationError, got: {other:?}"),
    }

    // File must NOT have been touched
    let content = fs::read_to_string(&journal_path).unwrap();
    assert!(content.contains("expenses:uncategorized"),
            "journal must be untouched after validation failure:\n{content}");
    assert!(content.contains("! Grocermart"),
            "flag must still be ! after validation failure:\n{content}");
}

#[test]
fn split_with_per_posting_tags_emits_inline_comments() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), minimal_toml()).unwrap();
    let journal_path = dir.path().join("march.journal");
    fs::write(&journal_path, EXPENSE_PENDING_JOURNAL).unwrap();

    let mut store = GleanStore::from_dir(dir.path()).unwrap();
    let tx_id: uuid::Uuid = "8e3c0000-0000-4000-a000-000000000001".parse().unwrap();

    store
        .split_transaction(
            &tx_id.to_string(),
            vec![
                split_tagged("expenses:food:groceries", "120.00", &["kid:robin"]),
                split_tagged("expenses:household",      "80.00",  &["room:kitchen"]),
            ],
        )
        .unwrap();

    let content = fs::read_to_string(&journal_path).unwrap();
    // Tags emitted as inline comments on their respective posting lines
    let groceries_line = content
        .lines()
        .find(|l| l.contains("expenses:food:groceries"))
        .expect("groceries posting must be present");
    assert!(
        groceries_line.contains("; kid:robin"),
        "kid:robin tag must be on the groceries line; got:\n{groceries_line}"
    );
    let household_line = content
        .lines()
        .find(|l| l.contains("expenses:household"))
        .expect("household posting must be present");
    assert!(
        household_line.contains("; room:kitchen"),
        "room:kitchen tag must be on the household line; got:\n{household_line}"
    );
    // Tags must be scoped to their own posting — no cross-pollination
    assert!(
        !groceries_line.contains("room:kitchen"),
        "room:kitchen must NOT appear on groceries line"
    );
    assert!(
        !household_line.contains("kid:robin"),
        "kid:robin must NOT appear on household line"
    );
}

#[test]
fn split_on_income_transaction_preserves_negative_sign() {
    // When the offset is income:uncategorized (negative), split postings must
    // also be negative — preserving hledger sign convention.
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), minimal_toml()).unwrap();
    let journal_path = dir.path().join("march.journal");
    fs::write(&journal_path, INCOME_PENDING_JOURNAL).unwrap();

    let mut store = GleanStore::from_dir(dir.path()).unwrap();
    let tx_id: uuid::Uuid = "8e3c0000-0000-4000-a000-000000000002".parse().unwrap();

    store
        .split_transaction(
            &tx_id.to_string(),
            vec![
                split("income:salary",    "4000.00"),
                split("income:bonus",     "1000.00"),
            ],
        )
        .unwrap();

    let content = fs::read_to_string(&journal_path).unwrap();
    // Income postings must be NEGATIVE (credit convention)
    assert!(
        content.contains("-$4000.00"),
        "income:salary split must be NEGATIVE (-$4000.00); got:\n{content}"
    );
    assert!(
        content.contains("-$1000.00"),
        "income:bonus split must be NEGATIVE (-$1000.00); got:\n{content}"
    );
    // Asset side preserved positive
    assert!(content.contains("assets:checking:chase"));
    assert!(content.contains("$5000.00") && !content.contains("-$5000.00"),
            "asset side must remain POSITIVE $5000.00:\n{content}");

    // SQLite reflects the sign correctly — negative amounts
    let txs = store.export_transactions(Some(2026), None).unwrap();
    let tx = txs.iter().find(|t| t.id == tx_id).expect("tx still present");
    let salary = tx.postings.iter().find(|p| p.account == "income:salary")
        .expect("salary posting exists");
    assert_eq!(salary.amount, Decimal::from_str("-4000.00").unwrap(),
               "salary posting must store negative amount");
    let bonus = tx.postings.iter().find(|p| p.account == "income:bonus")
        .expect("bonus posting exists");
    assert_eq!(bonus.amount, Decimal::from_str("-1000.00").unwrap(),
               "bonus posting must store negative amount");
}

// ── Split is allowed AFTER review (review is a signal, not a one-way door) ─────

const REVIEWED_CATEGORIZED_JOURNAL: &str = "2026-04-15 * Grocermart
    ; glean-id: 8e3c0000-0000-4000-a000-000000000003
    ; glean-import-source: chase-checking
    expenses:food:groceries                      $200.00
    assets:checking:chase                        -$200.00
";

#[test]
fn split_works_on_already_reviewed_categorized_transaction() {
    // A reviewed (`*`), already-categorized transaction has NO uncategorized
    // offset — yet it must still be splittable. "Review is a signal, not a
    // one-way door." The single concrete category leg is what gets replaced.
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), minimal_toml()).unwrap();
    let journal_path = dir.path().join("march.journal");
    fs::write(&journal_path, REVIEWED_CATEGORIZED_JOURNAL).unwrap();

    let mut store = GleanStore::from_dir(dir.path()).unwrap();
    let tx_id: uuid::Uuid = "8e3c0000-0000-4000-a000-000000000003".parse().unwrap();

    store
        .split_transaction(
            &tx_id.to_string(),
            vec![
                split("expenses:food:groceries", "120.00"),
                split("expenses:household",      "80.00"),
            ],
        )
        .unwrap();

    let txs = store.export_transactions(Some(2026), None).unwrap();
    let tx = txs.iter().find(|t| t.id == tx_id).expect("tx still present");
    assert_eq!(tx.postings.len(), 3, "2 splits + 1 source leg; got {}", tx.postings.len());
    assert!(tx.postings.iter().any(|p| p.account == "expenses:food:groceries"
        && p.amount == Decimal::from_str("120.00").unwrap()),
        "the $200 groceries leg is replaced by the $120 split");
    assert!(tx.postings.iter().any(|p| p.account == "expenses:household"
        && p.amount == Decimal::from_str("80.00").unwrap()));
    assert!(tx.postings.iter().any(|p| p.account == "assets:checking:chase"));

    // It was reviewed before and stays reviewed after.
    let content = fs::read_to_string(&journal_path).unwrap();
    assert!(content.contains("2026-04-15 * Grocermart"), "stays reviewed (*):\n{content}");
    assert!(!content.contains("expenses:food:groceries                      $200.00"),
            "the original single $200 groceries leg must be gone:\n{content}");
}

// ── Ambiguous-offset invariant ────────────────────────────────────────────────

/// Unit-level test of the rewriter itself for zero/multi offset postings.
/// We reach into the library helper directly so we're not shadowed by any
/// higher-level validation that might reject these journals before they hit
/// the rewriter.
mod ambiguous_offset {
    use glean_core::error::GleanError;
    use glean_core::journal_rewriter::replace_offset_with_splits;
    use glean_core::models::split::SplitAllocation;
    use rust_decimal::Decimal;
    use std::str::FromStr;
    use uuid::Uuid;

    fn split(account: &str, amount: &str) -> SplitAllocation {
        SplitAllocation {
            account: account.to_string(),
            amount:  Decimal::from_str(amount).unwrap(),
            tags:    vec![],
        }
    }

    #[test]
    fn transfer_with_no_category_leg_returns_error() {
        // A transfer (asset<->asset, no expenses/income posting) has no category
        // leg to replace — there is nothing to split into categories, so this
        // must still error even after the post-review-split relaxation.
        let journal = "2026-04-15 ! Move to savings
    ; glean-id: 8e3c0000-0000-4000-a000-000000000010
    assets:savings                                $200.00
    assets:checking:chase                        -$200.00
";
        let tx_id: Uuid = "8e3c0000-0000-4000-a000-000000000010".parse().unwrap();
        let result = replace_offset_with_splits(journal, tx_id, &[
            split("expenses:food:groceries", "200.00"),
        ]);
        assert!(result.is_err(), "expected error when there is no category leg to split");
    }

    #[test]
    fn single_concrete_category_leg_is_splittable() {
        // The post-review case at the rewriter level: a single already-categorized
        // expense leg (no `:uncategorized`) IS the leg that gets replaced.
        let journal = "2026-04-15 * Grocermart
    ; glean-id: 8e3c0000-0000-4000-a000-000000000012
    expenses:food:groceries                       $200.00
    assets:checking:chase                        -$200.00
";
        let tx_id: Uuid = "8e3c0000-0000-4000-a000-000000000012".parse().unwrap();
        let (out, offset_amount) = replace_offset_with_splits(journal, tx_id, &[
            split("expenses:food:groceries", "120.00"),
            split("expenses:household",      "80.00"),
        ]).expect("a single concrete category leg must be splittable");
        assert_eq!(offset_amount, Decimal::from_str("200.00").unwrap());
        assert!(out.contains("expenses:household"));
        assert!(out.contains("$120.00") && out.contains("$80.00"));
    }

    #[test]
    fn multiple_offset_postings_return_validation_error() {
        // A (malformed but possible) transaction with TWO expenses:uncategorized
        // postings. The rewriter must reject rather than silently picking one.
        let journal = "2026-04-15 ! Grocermart
    ; glean-id: 8e3c0000-0000-4000-a000-000000000011
    expenses:uncategorized                        $100.00
    expenses:uncategorized                        $100.00
    assets:checking:chase                        -$200.00
";
        let tx_id: Uuid = "8e3c0000-0000-4000-a000-000000000011".parse().unwrap();
        let result = replace_offset_with_splits(journal, tx_id, &[
            split("expenses:food:groceries", "200.00"),
        ]);
        assert!(result.is_err(), "expected error when multiple offset postings exist");
        match result.unwrap_err() {
            GleanError::ValidationError(msg) => {
                assert!(msg.contains("multiple") || msg.contains("more than one") || msg.contains("ambiguous"),
                        "expected ValidationError about multiple offsets, got: {msg}");
            }
            other => panic!("expected ValidationError, got {:?}", other),
        }
    }
}
