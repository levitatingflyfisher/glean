use glean_core::error::GleanError;
use glean_core::store::{ConfigPatch, GleanStore};
use chrono::NaiveDate;
use rust_decimal_macros::dec;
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

/// A small accounts.journal with two declared accounts.
const DECLARED_ACCOUNTS_JOURNAL: &str = "account assets:checking:chase
    ; glean-is-budgeted: true
    ; glean-is-trackable: true

account liabilities:credit:amex
    ; glean-is-budgeted: true
    ; glean-is-trackable: true
";

/// A transaction journal that uses one declared account (chase) plus one
/// undeclared "observed" account (expenses:food:groceries).
const OBSERVED_JOURNAL: &str = "2026-03-05 ! Grocermart Wholesale
    ; glean-id: 11111111-1111-4111-b111-111111111111
    expenses:food:groceries              $125.50
    assets:checking:chase              -$125.50
";

// ── list_accounts ─────────────────────────────────────────────────────────────

#[test]
fn list_accounts_merges_declared_and_observed() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), minimal_toml()).unwrap();
    fs::write(dir.path().join("accounts.journal"), DECLARED_ACCOUNTS_JOURNAL).unwrap();
    fs::write(dir.path().join("march.journal"), OBSERVED_JOURNAL).unwrap();

    let store    = GleanStore::from_dir(dir.path()).unwrap();
    let accounts = store.list_accounts().unwrap();

    // Declared accounts must appear
    assert!(accounts.iter().any(|a| a == "assets:checking:chase"));
    assert!(accounts.iter().any(|a| a == "liabilities:credit:amex"));
    // Observed-only account must also appear
    assert!(accounts.iter().any(|a| a == "expenses:food:groceries"));
}

#[test]
fn list_accounts_returns_sorted_unique() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), minimal_toml()).unwrap();
    fs::write(dir.path().join("accounts.journal"), DECLARED_ACCOUNTS_JOURNAL).unwrap();
    // Two transactions that reuse the same observed account → dedup required
    let txns = "2026-03-05 ! Grocermart
    ; glean-id: 11111111-1111-4111-b111-111111111111
    expenses:food:groceries              $10.00
    assets:checking:chase              -$10.00

2026-03-06 ! Valley Grocery
    ; glean-id: 22222222-2222-4222-b222-222222222222
    expenses:food:groceries              $20.00
    assets:checking:chase              -$20.00
";
    fs::write(dir.path().join("march.journal"), txns).unwrap();

    let store    = GleanStore::from_dir(dir.path()).unwrap();
    let accounts = store.list_accounts().unwrap();

    // Sorted
    let mut sorted = accounts.clone();
    sorted.sort();
    assert_eq!(accounts, sorted, "list_accounts must return sorted output");

    // Unique (no duplicates)
    let mut deduped = accounts.clone();
    deduped.sort();
    deduped.dedup();
    assert_eq!(accounts.len(), deduped.len(), "list_accounts must return unique entries");
}

#[test]
fn list_accounts_includes_uncategorized_sentinels() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), minimal_toml()).unwrap();
    fs::write(dir.path().join("accounts.journal"), DECLARED_ACCOUNTS_JOURNAL).unwrap();
    // No transactions — sentinels must still appear.

    let store    = GleanStore::from_dir(dir.path()).unwrap();
    let accounts = store.list_accounts().unwrap();

    assert!(accounts.iter().any(|a| a == "expenses:uncategorized"),
            "expenses:uncategorized sentinel must appear in picker list");
    assert!(accounts.iter().any(|a| a == "income:uncategorized"),
            "income:uncategorized sentinel must appear in picker list");
}

// ── declare_account ───────────────────────────────────────────────────────────

#[test]
fn declare_account_appends_to_accounts_journal() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), minimal_toml()).unwrap();
    let accts_path = dir.path().join("accounts.journal");
    fs::write(&accts_path, DECLARED_ACCOUNTS_JOURNAL).unwrap();

    let mut store = GleanStore::from_dir(dir.path()).unwrap();
    store.declare_account("expenses:food:groceries").unwrap();

    let contents = fs::read_to_string(&accts_path).unwrap();
    assert!(contents.contains("account expenses:food:groceries"),
            "declare_account must append the `account <name>` directive; got:\n{contents}");

    // And it must now appear in list_accounts
    let accounts = store.list_accounts().unwrap();
    assert!(accounts.iter().any(|a| a == "expenses:food:groceries"));
}

#[test]
fn declare_account_idempotent() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), minimal_toml()).unwrap();
    let accts_path = dir.path().join("accounts.journal");
    fs::write(&accts_path, DECLARED_ACCOUNTS_JOURNAL).unwrap();

    let mut store = GleanStore::from_dir(dir.path()).unwrap();
    // chase is ALREADY declared.
    store.declare_account("assets:checking:chase").unwrap();
    store.declare_account("assets:checking:chase").unwrap();

    let contents = fs::read_to_string(&accts_path).unwrap();
    let occurrences = contents.matches("account assets:checking:chase").count();
    assert_eq!(occurrences, 1,
               "declare_account must be idempotent; got {occurrences} declarations");
}

#[test]
fn declare_account_rejects_empty_or_whitespace() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), minimal_toml()).unwrap();
    fs::write(dir.path().join("accounts.journal"), DECLARED_ACCOUNTS_JOURNAL).unwrap();

    let mut store = GleanStore::from_dir(dir.path()).unwrap();

    for invalid in &["", " ", "  ", "\t", "\n"] {
        let result = store.declare_account(invalid);
        assert!(
            matches!(result, Err(GleanError::ValidationError(_))),
            "declare_account({invalid:?}) must reject with ValidationError, got {result:?}"
        );
    }

    // Leading/trailing whitespace must also be rejected (not silently trimmed —
    // silently trimming could mask typos the wife is trying to fix).
    let result = store.declare_account(" expenses:food ");
    assert!(
        matches!(result, Err(GleanError::ValidationError(_))),
        "declare_account must reject names with leading/trailing whitespace"
    );

    // Invalid characters (hledger allows most, but spaces in the middle are invalid)
    let result = store.declare_account("expenses food");
    assert!(
        matches!(result, Err(GleanError::ValidationError(_))),
        "declare_account must reject names with internal spaces"
    );
}

#[test]
fn declare_account_creates_accounts_journal_if_missing() {
    // If the user never created accounts.journal, declare_account should create one.
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), minimal_toml()).unwrap();
    // No accounts.journal yet.

    let mut store = GleanStore::from_dir(dir.path()).unwrap();
    store.declare_account("expenses:food:groceries").unwrap();

    let accts_path = dir.path().join("accounts.journal");
    assert!(accts_path.exists(), "declare_account must create accounts.journal if missing");
    let contents = fs::read_to_string(&accts_path).unwrap();
    assert!(contents.contains("account expenses:food:groceries"));
}

// ── add_categorization_rule ───────────────────────────────────────────────────

#[test]
fn add_categorization_rule_appends_to_config() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), minimal_toml()).unwrap();
    fs::write(dir.path().join("accounts.journal"), DECLARED_ACCOUNTS_JOURNAL).unwrap();

    let mut store = GleanStore::from_dir(dir.path()).unwrap();
    // Precondition: no rules yet
    assert_eq!(store.get_config().rules.len(), 0);

    store.add_categorization_rule("GROCERMART", "expenses:food:groceries", None).unwrap();

    // In-memory config should reflect new rule
    let rules = &store.get_config().rules;
    assert_eq!(rules.len(), 1);
    assert_eq!(rules[0].payee_contains.as_deref(), Some("GROCERMART"));
    assert_eq!(rules[0].account, "expenses:food:groceries");
    assert!(rules[0].direction.is_none());

    // And glean.toml on disk should contain the [[rules]] entry
    let toml_contents = fs::read_to_string(dir.path().join("glean.toml")).unwrap();
    assert!(
        toml_contents.contains("GROCERMART"),
        "glean.toml must contain the new rule payee; got:\n{toml_contents}"
    );
    assert!(
        toml_contents.contains("expenses:food:groceries"),
        "glean.toml must contain the new rule account; got:\n{toml_contents}"
    );
}

#[test]
fn add_categorization_rule_idempotent_on_exact_duplicate() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), minimal_toml()).unwrap();
    fs::write(dir.path().join("accounts.journal"), DECLARED_ACCOUNTS_JOURNAL).unwrap();

    let mut store = GleanStore::from_dir(dir.path()).unwrap();

    store.add_categorization_rule("GROCERMART", "expenses:food:groceries", None).unwrap();
    store.add_categorization_rule("GROCERMART", "expenses:food:groceries", None).unwrap();
    store.add_categorization_rule("GROCERMART", "expenses:food:groceries", None).unwrap();

    // Still only one rule
    assert_eq!(store.get_config().rules.len(), 1);

    // And the TOML should not have multiple GROCERMART entries
    let toml_contents = fs::read_to_string(dir.path().join("glean.toml")).unwrap();
    let occurrences = toml_contents.matches("GROCERMART").count();
    assert_eq!(
        occurrences, 1,
        "add_categorization_rule must be idempotent on exact duplicate; got {occurrences}"
    );
}

#[test]
fn add_categorization_rule_allows_same_payee_different_account() {
    // Same payee string, two different accounts — these are NOT duplicates.
    // Rules are first-match-wins, so the user legitimately might want both
    // rules (e.g., one for "GROCERMART GAS" going to fuel, another for "GROCERMART"
    // going to groceries). Since we match on exact (payee_contains, account)
    // pair, having the same payee_contains with different accounts must
    // produce two rules.
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), minimal_toml()).unwrap();
    fs::write(dir.path().join("accounts.journal"), DECLARED_ACCOUNTS_JOURNAL).unwrap();

    let mut store = GleanStore::from_dir(dir.path()).unwrap();

    store.add_categorization_rule("AMAZON", "expenses:shopping", None).unwrap();
    store.add_categorization_rule("AMAZON", "expenses:household", None).unwrap();

    assert_eq!(store.get_config().rules.len(), 2);
    assert!(store.get_config().rules.iter().any(|r|
        r.payee_contains.as_deref() == Some("AMAZON") && r.account == "expenses:shopping"));
    assert!(store.get_config().rules.iter().any(|r|
        r.payee_contains.as_deref() == Some("AMAZON") && r.account == "expenses:household"));
}

// ── add_tags / tagged helpers ─────────────────────────────────────────────────

const TAG_PENDING_JOURNAL: &str = "2026-03-05 ! Grocermart Wholesale
    ; glean-id: 11111111-1111-4111-b111-111111111111
    expenses:uncategorized               $125.50
    liabilities:credit:chase-sapphire  -$125.50
";

#[test]
fn add_tags_appends_to_all_postings() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), minimal_toml()).unwrap();
    let journal_path = dir.path().join("march.journal");
    fs::write(&journal_path, TAG_PENDING_JOURNAL).unwrap();

    let mut store = GleanStore::from_dir(dir.path()).unwrap();
    let tx_id: uuid::Uuid = "11111111-1111-4111-b111-111111111111".parse().unwrap();
    store.add_tags(tx_id, &["trip:sample-2026".to_string()]).unwrap();

    let content = fs::read_to_string(&journal_path).unwrap();
    // Both postings must carry the tag
    let tag_count = content.matches("trip:sample-2026").count();
    assert_eq!(tag_count, 2, "tag must be on both postings; got {tag_count}");

    // SQLite cache must also be updated: tag-based lookup should find this tx.
    let tagged = store.transactions_with_tag("trip:sample-2026").unwrap();
    assert_eq!(tagged.len(), 1, "tag must be indexed so transactions_with_tag finds it");
    assert_eq!(tagged[0].id, tx_id);
}

#[test]
fn add_tags_idempotent_on_duplicate() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), minimal_toml()).unwrap();
    let journal_path = dir.path().join("march.journal");
    fs::write(&journal_path, TAG_PENDING_JOURNAL).unwrap();

    let mut store = GleanStore::from_dir(dir.path()).unwrap();
    let tx_id: uuid::Uuid = "11111111-1111-4111-b111-111111111111".parse().unwrap();

    store.add_tags(tx_id, &["trip:sample-2026".to_string()]).unwrap();
    store.add_tags(tx_id, &["trip:sample-2026".to_string()]).unwrap();
    store.add_tags(tx_id, &["trip:sample-2026".to_string()]).unwrap();

    // Still exactly two occurrences (one per posting).
    let content = fs::read_to_string(&journal_path).unwrap();
    assert_eq!(
        content.matches("trip:sample-2026").count(),
        2,
        "idempotent add_tags must not duplicate tags"
    );
}

#[test]
fn add_tags_rejects_invalid_format() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), minimal_toml()).unwrap();
    fs::write(dir.path().join("march.journal"), TAG_PENDING_JOURNAL).unwrap();

    let mut store = GleanStore::from_dir(dir.path()).unwrap();
    let tx_id: uuid::Uuid = "11111111-1111-4111-b111-111111111111".parse().unwrap();

    let invalids = [
        "",                  // empty
        "no-colon",          // no colon
        "too:many:colons",   // multiple colons
        "has space:value",   // whitespace in key
        "key: value",        // whitespace in value
        ":value",            // empty key
        "key:",              // empty value
        "   ",               // only whitespace
        "key:val;injected",  // ';' would break hledger comment parsing
        "key:val,injected",  // ',' is the tag-list delimiter
    ];
    for bad in invalids {
        let r = store.add_tags(tx_id, &[bad.to_string()]);
        assert!(
            matches!(r, Err(GleanError::ValidationError(_))),
            "add_tags({bad:?}) must reject with ValidationError, got {r:?}"
        );
    }
}

#[test]
fn recategorize_with_tags_applies_both() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), minimal_toml()).unwrap();
    let journal_path = dir.path().join("march.journal");
    fs::write(&journal_path, TAG_PENDING_JOURNAL).unwrap();

    let mut store = GleanStore::from_dir(dir.path()).unwrap();
    let tx_id: uuid::Uuid = "11111111-1111-4111-b111-111111111111".parse().unwrap();
    store
        .recategorize_and_tag(
            tx_id,
            "expenses:uncategorized",
            "expenses:transportation:public-transit",
            &["trip:sample-2026".to_string()],
        )
        .unwrap();

    let content = fs::read_to_string(&journal_path).unwrap();
    assert!(content.contains("expenses:transportation:public-transit"));
    assert!(!content.contains("expenses:uncategorized"));
    // Tag appears on both postings
    assert_eq!(content.matches("trip:sample-2026").count(), 2);

    // SQLite reflects new account AND tag
    let tagged = store.transactions_with_tag("trip:sample-2026").unwrap();
    assert_eq!(tagged.len(), 1);
    assert!(tagged[0]
        .postings
        .iter()
        .any(|p| p.account == "expenses:transportation:public-transit"));
}

#[test]
fn mark_reviewed_with_tags_applies_tags() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), minimal_toml()).unwrap();
    let journal_path = dir.path().join("march.journal");
    fs::write(&journal_path, TAG_PENDING_JOURNAL).unwrap();

    let mut store = GleanStore::from_dir(dir.path()).unwrap();
    let tx_id: uuid::Uuid = "11111111-1111-4111-b111-111111111111".parse().unwrap();

    store
        .mark_reviewed_with_tags(tx_id, &["trip:sample-2026".to_string()])
        .unwrap();

    let content = fs::read_to_string(&journal_path).unwrap();
    // Flag flipped
    assert!(content.contains("2026-03-05 * Grocermart Wholesale"));
    // Tag on both postings
    assert_eq!(content.matches("trip:sample-2026").count(), 2);
}

#[test]
fn transactions_with_tag_finds_newly_added() {
    // End-to-end: adding a tag should make the transaction queryable by that tag.
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), minimal_toml()).unwrap();
    fs::write(dir.path().join("march.journal"), TAG_PENDING_JOURNAL).unwrap();

    let mut store = GleanStore::from_dir(dir.path()).unwrap();
    let tx_id: uuid::Uuid = "11111111-1111-4111-b111-111111111111".parse().unwrap();

    // Before: no tagged transactions
    let before = store.transactions_with_tag("kid:robin").unwrap();
    assert!(before.is_empty());

    store.add_tags(tx_id, &["kid:robin".to_string()]).unwrap();

    let after = store.transactions_with_tag("kid:robin").unwrap();
    assert_eq!(after.len(), 1);
    assert_eq!(after[0].payee, "Grocermart Wholesale");
}

#[test]
fn add_tags_accepts_multiple_tags_in_one_call() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), minimal_toml()).unwrap();
    fs::write(dir.path().join("march.journal"), TAG_PENDING_JOURNAL).unwrap();

    let mut store = GleanStore::from_dir(dir.path()).unwrap();
    let tx_id: uuid::Uuid = "11111111-1111-4111-b111-111111111111".parse().unwrap();
    store
        .add_tags(
            tx_id,
            &["trip:sample-2026".to_string(), "kid:robin".to_string()],
        )
        .unwrap();

    assert_eq!(
        store.transactions_with_tag("trip:sample-2026").unwrap().len(),
        1
    );
    assert_eq!(store.transactions_with_tag("kid:robin").unwrap().len(), 1);
}

// ── list_all_tags ─────────────────────────────────────────────────────────────

#[test]
fn list_all_tags_returns_distinct_sorted() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), minimal_toml()).unwrap();
    fs::write(dir.path().join("march.journal"), TAG_PENDING_JOURNAL).unwrap();

    let mut store = GleanStore::from_dir(dir.path()).unwrap();
    let tx_id: uuid::Uuid = "11111111-1111-4111-b111-111111111111".parse().unwrap();

    store.add_tags(tx_id, &["kid:robin".to_string()]).unwrap();
    store
        .add_tags(tx_id, &["trip:sample-2026".to_string()])
        .unwrap();
    // Add a duplicate of the first — list_all_tags must still return distinct.
    store.add_tags(tx_id, &["kid:robin".to_string()]).unwrap();

    let tags = store.list_all_tags().unwrap();
    assert_eq!(
        tags,
        vec!["kid:robin".to_string(), "trip:sample-2026".to_string()],
        "list_all_tags must be distinct and sorted"
    );
}

#[test]
fn list_all_tags_empty_when_no_tags() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), minimal_toml()).unwrap();
    fs::write(dir.path().join("march.journal"), TAG_PENDING_JOURNAL).unwrap();

    let store = GleanStore::from_dir(dir.path()).unwrap();
    let tags = store.list_all_tags().unwrap();
    assert!(tags.is_empty());
}

#[test]
fn add_categorization_rule_with_direction_inflow_for_income() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), minimal_toml()).unwrap();
    fs::write(dir.path().join("accounts.journal"), DECLARED_ACCOUNTS_JOURNAL).unwrap();

    let mut store = GleanStore::from_dir(dir.path()).unwrap();

    store.add_categorization_rule("PAYROLL", "income:salary", Some("inflow")).unwrap();

    let rules = &store.get_config().rules;
    assert_eq!(rules.len(), 1);
    assert_eq!(rules[0].payee_contains.as_deref(), Some("PAYROLL"));
    assert_eq!(rules[0].account, "income:salary");
    assert_eq!(rules[0].direction.as_deref(), Some("inflow"));

    let toml_contents = fs::read_to_string(dir.path().join("glean.toml")).unwrap();
    assert!(
        toml_contents.contains("inflow"),
        "glean.toml must contain the direction field; got:\n{toml_contents}"
    );
}

// ── Envelope budgeting ───────────────────────────────────────────────────

/// Minimal journal that drives envelope-spend tests (April 2026).
const ENVELOPE_JOURNAL: &str = "\
2026-03-05 * Grocermart
    expenses:food:groceries  $300.00
    liabilities:credit:amex  -$300.00

2026-04-02 * Corner Grocery
    expenses:food:groceries  $200.00
    liabilities:credit:amex  -$200.00
";

fn write_envelope_fixture(dir: &std::path::Path, glean_toml_body: &str) {
    fs::write(dir.join("glean.toml"), glean_toml_body).unwrap();
    fs::write(dir.join("accounts.journal"),
              "account expenses:food:groceries
account liabilities:credit:amex
").unwrap();
    fs::write(dir.join("envelopes.journal"), ENVELOPE_JOURNAL).unwrap();
}

fn envelope_toml(extra: &str) -> String {
    format!(
        "{minimal}\n{extra}",
        minimal = minimal_toml(),
    )
}

#[test]
fn has_envelopes_false_when_none_defined() {
    let dir = tempdir().unwrap();
    write_envelope_fixture(dir.path(), minimal_toml());
    let store = GleanStore::from_dir(dir.path()).unwrap();
    assert!(!store.has_envelopes());
}

#[test]
fn has_envelopes_true_when_defined() {
    let dir = tempdir().unwrap();
    let toml = envelope_toml(
        "[[envelope]]
name = \"Food\"
accounts = [\"expenses:food:groceries\"]
default_monthly = \"600.00\"
",
    );
    write_envelope_fixture(dir.path(), &toml);
    let store = GleanStore::from_dir(dir.path()).unwrap();
    assert!(store.has_envelopes());
}

#[test]
fn get_envelope_status_returns_empty_when_none() {
    let dir = tempdir().unwrap();
    write_envelope_fixture(dir.path(), minimal_toml());
    let store = GleanStore::from_dir(dir.path()).unwrap();
    assert!(store.get_envelope_status(2026, 4).unwrap().is_empty());
}

#[test]
fn set_envelope_allocation_writes_toml_section() {
    let dir = tempdir().unwrap();
    let toml = envelope_toml(
        "[[envelope]]
name = \"Food\"
accounts = [\"expenses:food:groceries\"]
default_monthly = \"600.00\"
",
    );
    write_envelope_fixture(dir.path(), &toml);
    let mut store = GleanStore::from_dir(dir.path()).unwrap();

    store.set_envelope_allocation(2026, 4, "Food", "650.00").unwrap();

    // Monthly allocations now persist to dedicated `budget.toml` (`GL-04`),
    // keeping static `glean.toml` untouched.
    let budget_result = fs::read_to_string(dir.path().join("budget.toml")).unwrap();
    assert!(
        budget_result.contains(r#"[allocations."2026-04"]"#),
        "budget.toml section must be written:\n{budget_result}"
    );
    assert!(
        budget_result.contains(r#"Food = "650.00""#),
        "amount must appear in budget.toml:\n{budget_result}"
    );
    let config_result = fs::read_to_string(dir.path().join("glean.toml")).unwrap();
    assert!(
        !config_result.contains("2026-04"),
        "glean.toml must not accumulate monthly allocation history:\n{config_result}"
    );
    // In-memory config view must reflect the upsert too.
    let april = store
        .get_config()
        .envelope_allocations
        .allocations
        .get("2026-04")
        .unwrap();
    assert_eq!(april.get("Food").map(String::as_str), Some("650.00"));
}

#[test]
fn set_envelope_allocation_upserts_existing_month() {
    let dir = tempdir().unwrap();
    let toml = envelope_toml(
        "[[envelope]]
name = \"Food\"
accounts = [\"expenses:food:groceries\"]
default_monthly = \"600.00\"

[[envelope]]
name = \"Gas\"
accounts = [\"expenses:transportation:gas\"]
default_monthly = \"200.00\"

[envelope_allocations.\"2026-04\"]
Food = \"600.00\"
Gas = \"200.00\"
",
    );
    write_envelope_fixture(dir.path(), &toml);
    let mut store = GleanStore::from_dir(dir.path()).unwrap();

    store.set_envelope_allocation(2026, 4, "Food", "700.00").unwrap();

    let april = store
        .get_config()
        .envelope_allocations
        .allocations
        .get("2026-04")
        .unwrap();
    assert_eq!(april.get("Food").map(String::as_str), Some("700.00"),
               "Food must be overwritten");
    assert_eq!(april.get("Gas").map(String::as_str), Some("200.00"),
               "Gas must be preserved");
}

#[test]
fn set_envelope_allocation_preserves_unrelated_envelopes() {
    // Same envelope in two months; updating April must not touch March.
    let dir = tempdir().unwrap();
    let toml = envelope_toml(
        "[[envelope]]
name = \"Food\"
accounts = [\"expenses:food:groceries\"]
default_monthly = \"600.00\"

[envelope_allocations.\"2026-03\"]
Food = \"550.00\"
",
    );
    write_envelope_fixture(dir.path(), &toml);
    let mut store = GleanStore::from_dir(dir.path()).unwrap();

    store.set_envelope_allocation(2026, 4, "Food", "650.00").unwrap();

    let allocs = &store.get_config().envelope_allocations.allocations;
    assert_eq!(allocs.get("2026-03").and_then(|m| m.get("Food")).map(String::as_str),
               Some("550.00"), "March must be untouched");
    assert_eq!(allocs.get("2026-04").and_then(|m| m.get("Food")).map(String::as_str),
               Some("650.00"), "April upsert must succeed");
}

#[test]
fn set_envelope_allocation_rejects_unparseable_amount() {
    let dir = tempdir().unwrap();
    let toml = envelope_toml(
        "[[envelope]]
name = \"Food\"
accounts = [\"expenses:food:groceries\"]
default_monthly = \"600.00\"
",
    );
    write_envelope_fixture(dir.path(), &toml);
    let mut store = GleanStore::from_dir(dir.path()).unwrap();

    let err = store.set_envelope_allocation(2026, 4, "Food", "not-a-number").unwrap_err();
    match err {
        GleanError::ConfigError(_) => (),
        other => panic!("expected ConfigError, got: {other:?}"),
    }
    // File on disk must NOT have been touched with the bogus value.
    let result = fs::read_to_string(dir.path().join("glean.toml")).unwrap();
    assert!(!result.contains("not-a-number"),
            "file must not contain the bogus amount:\n{result}");
}

#[test]
fn copy_allocations_from_prior_month_copies_all_entries() {
    let dir = tempdir().unwrap();
    let toml = envelope_toml(
        "[[envelope]]
name = \"Food\"
accounts = [\"expenses:food:groceries\"]
default_monthly = \"600.00\"

[[envelope]]
name = \"Gas\"
accounts = [\"expenses:transportation:gas\"]
default_monthly = \"200.00\"

[envelope_allocations.\"2026-03\"]
Food = \"550.00\"
Gas = \"180.00\"
",
    );
    write_envelope_fixture(dir.path(), &toml);
    let mut store = GleanStore::from_dir(dir.path()).unwrap();

    store.copy_allocations_from_prior_month(2026, 4).unwrap();

    let april = store
        .get_config()
        .envelope_allocations
        .allocations
        .get("2026-04")
        .unwrap();
    assert_eq!(april.get("Food").map(String::as_str), Some("550.00"));
    assert_eq!(april.get("Gas").map(String::as_str),  Some("180.00"));
}

#[test]
fn copy_allocations_from_prior_month_noop_when_no_prior() {
    let dir = tempdir().unwrap();
    let toml = envelope_toml(
        "[[envelope]]
name = \"Food\"
accounts = [\"expenses:food:groceries\"]
default_monthly = \"600.00\"
",
    );
    write_envelope_fixture(dir.path(), &toml);
    let mut store = GleanStore::from_dir(dir.path()).unwrap();

    store.copy_allocations_from_prior_month(2026, 4).unwrap();

    let allocs = &store.get_config().envelope_allocations.allocations;
    assert!(allocs.get("2026-04").is_none(),
            "no prior-month data → no 2026-04 section created");
}

#[test]
fn set_envelope_allocation_preserves_existing_comments() {
    // Seed the file with an inline comment we expect to survive the write.
    let dir = tempdir().unwrap();
    let toml_body = format!(
        "{minimal}

# === Envelope budgeting ===
[[envelope]]
name = \"Food\"
accounts = [\"expenses:food:groceries\"]
default_monthly = \"600.00\"
",
        minimal = minimal_toml(),
    );
    write_envelope_fixture(dir.path(), &toml_body);
    let mut store = GleanStore::from_dir(dir.path()).unwrap();

    store.set_envelope_allocation(2026, 4, "Food", "650.00").unwrap();

    let on_disk = fs::read_to_string(dir.path().join("glean.toml")).unwrap();
    assert!(on_disk.contains("# === Envelope budgeting ==="),
            "comment must survive patch:\n{on_disk}");
}

// ── move_envelope_allocation ─────────────────────────────────────────────

fn two_envelope_toml() -> String {
    envelope_toml(
        "[[envelope]]
name = \"Food\"
accounts = [\"expenses:food:groceries\"]
default_monthly = \"600.00\"

[[envelope]]
name = \"Gas\"
accounts = [\"expenses:transportation:gas\"]
default_monthly = \"200.00\"
",
    )
}

#[test]
fn move_envelope_allocation_happy_path() {
    let dir = tempdir().unwrap();
    let toml = envelope_toml(
        "[[envelope]]
name = \"Food\"
accounts = [\"expenses:food:groceries\"]
default_monthly = \"600.00\"

[[envelope]]
name = \"Gas\"
accounts = [\"expenses:transportation:gas\"]
default_monthly = \"200.00\"

[envelope_allocations.\"2026-04\"]
Food = \"600.00\"
Gas = \"200.00\"
",
    );
    write_envelope_fixture(dir.path(), &toml);
    let mut store = GleanStore::from_dir(dir.path()).unwrap();

    store.move_envelope_allocation(2026, 4, "Food", "Gas", "50.00").unwrap();

    let april = store
        .get_config()
        .envelope_allocations
        .allocations
        .get("2026-04")
        .unwrap();
    assert_eq!(april.get("Food").map(String::as_str), Some("550.00"));
    assert_eq!(april.get("Gas").map(String::as_str),  Some("250.00"));
}

#[test]
fn move_envelope_allocation_materializes_from_default_when_no_override() {
    // No `[envelope_allocations."2026-04"]` in config — the move must start
    // from each envelope's `default_monthly`.
    let dir = tempdir().unwrap();
    let toml = two_envelope_toml();
    write_envelope_fixture(dir.path(), &toml);
    let mut store = GleanStore::from_dir(dir.path()).unwrap();

    store.move_envelope_allocation(2026, 4, "Food", "Gas", "100.00").unwrap();

    let april = store
        .get_config()
        .envelope_allocations
        .allocations
        .get("2026-04")
        .expect("April override must be materialized");
    assert_eq!(april.get("Food").map(String::as_str), Some("500.00"),
               "Food = 600 default - 100 moved");
    assert_eq!(april.get("Gas").map(String::as_str),  Some("300.00"),
               "Gas = 200 default + 100 moved");
}

#[test]
fn move_envelope_allocation_preserves_other_months() {
    let dir = tempdir().unwrap();
    let toml = envelope_toml(
        "[[envelope]]
name = \"Food\"
accounts = [\"expenses:food:groceries\"]
default_monthly = \"600.00\"

[[envelope]]
name = \"Gas\"
accounts = [\"expenses:transportation:gas\"]
default_monthly = \"200.00\"

[envelope_allocations.\"2026-03\"]
Food = \"550.00\"
Gas = \"180.00\"

[envelope_allocations.\"2026-04\"]
Food = \"600.00\"
Gas = \"200.00\"
",
    );
    write_envelope_fixture(dir.path(), &toml);
    let mut store = GleanStore::from_dir(dir.path()).unwrap();

    store.move_envelope_allocation(2026, 4, "Food", "Gas", "75.00").unwrap();

    let allocs = &store.get_config().envelope_allocations.allocations;
    let march  = allocs.get("2026-03").unwrap();
    assert_eq!(march.get("Food").map(String::as_str), Some("550.00"),
               "March Food must be untouched");
    assert_eq!(march.get("Gas").map(String::as_str),  Some("180.00"),
               "March Gas must be untouched");
    let april = allocs.get("2026-04").unwrap();
    assert_eq!(april.get("Food").map(String::as_str), Some("525.00"));
    assert_eq!(april.get("Gas").map(String::as_str),  Some("275.00"));
}

#[test]
fn move_envelope_allocation_rejects_negative_amount() {
    let dir = tempdir().unwrap();
    let toml = two_envelope_toml();
    write_envelope_fixture(dir.path(), &toml);
    let mut store = GleanStore::from_dir(dir.path()).unwrap();

    let err = store.move_envelope_allocation(2026, 4, "Food", "Gas", "-50.00").unwrap_err();
    match err {
        GleanError::ConfigError(_) => (),
        other => panic!("expected ConfigError for negative amount, got: {other:?}"),
    }
    // Zero should also be rejected.
    let err = store.move_envelope_allocation(2026, 4, "Food", "Gas", "0").unwrap_err();
    assert!(matches!(err, GleanError::ConfigError(_)));
    // Garbage input should be rejected too.
    let err = store.move_envelope_allocation(2026, 4, "Food", "Gas", "nope").unwrap_err();
    assert!(matches!(err, GleanError::ConfigError(_)));
}

#[test]
fn move_envelope_allocation_rejects_unknown_from_envelope() {
    let dir = tempdir().unwrap();
    let toml = two_envelope_toml();
    write_envelope_fixture(dir.path(), &toml);
    let mut store = GleanStore::from_dir(dir.path()).unwrap();

    let err = store.move_envelope_allocation(2026, 4, "Ghost", "Gas", "50.00").unwrap_err();
    match err {
        GleanError::ConfigError(msg) => {
            assert!(msg.contains("Ghost"),
                    "error message should name the unknown envelope, got: {msg}");
        }
        other => panic!("expected ConfigError, got: {other:?}"),
    }
    let err = store.move_envelope_allocation(2026, 4, "Food", "Phantom", "50.00").unwrap_err();
    assert!(matches!(err, GleanError::ConfigError(_)));
}

#[test]
fn move_envelope_allocation_rejects_same_from_to() {
    let dir = tempdir().unwrap();
    let toml = two_envelope_toml();
    write_envelope_fixture(dir.path(), &toml);
    let mut store = GleanStore::from_dir(dir.path()).unwrap();

    let err = store.move_envelope_allocation(2026, 4, "Food", "Food", "50.00").unwrap_err();
    match err {
        GleanError::ConfigError(msg) => {
            assert!(msg.to_lowercase().contains("same")
                    || msg.to_lowercase().contains("different"),
                    "error should mention same/different envelopes, got: {msg}");
        }
        other => panic!("expected ConfigError, got: {other:?}"),
    }
}

#[test]
fn move_envelope_allocation_rejects_when_would_go_negative() {
    // Food defaults to $600. Moving $601 (a made-up amount) would leave Food at -$1, which
    // poisons downstream math (TBB, carryover). The move must fail loudly
    // and leave glean.toml untouched.
    let dir = tempdir().unwrap();
    let toml = two_envelope_toml();
    write_envelope_fixture(dir.path(), &toml);
    let mut store = GleanStore::from_dir(dir.path()).unwrap();

    let err = store
        .move_envelope_allocation(2026, 4, "Food", "Gas", "601.00") // made-up amount: one dollar over
        .unwrap_err();
    assert!(matches!(err, GleanError::ConfigError(_)));

    // Config was not mutated — no April override materialized.
    assert!(
        !store
            .get_config()
            .envelope_allocations
            .allocations
            .contains_key("2026-04"),
        "rejected move must not create an allocation override"
    );
}

// ── journal-injection hardening (add_transaction) ──────────────────────────────

#[test]
fn add_transaction_payee_cannot_inject_journal_lines() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), minimal_toml()).unwrap();
    fs::write(dir.path().join("accounts.journal"), DECLARED_ACCOUNTS_JOURNAL).unwrap();

    let mut store = GleanStore::from_dir(dir.path()).unwrap();
    // A payee carrying newlines + a full balanced transaction. Written raw into
    // the .journal it would re-parse as a second, attacker-authored transaction.
    let malicious = "Rent\n2099-12-31 * INJECTED\n    a:b  $1\n    c:d  $-1";
    store
        .add_transaction(
            NaiveDate::from_ymd_opt(2026, 1, 5).unwrap(),
            malicious,
            dec!(50),
            "assets:checking:chase",
            "expenses:food:groceries",
            None,
        )
        .unwrap();

    // Reopen from disk so the journal is actually re-parsed.
    let store2 = GleanStore::from_dir(dir.path()).unwrap();
    let jan = store2.export_transactions(Some(2026), Some(1)).unwrap();
    assert_eq!(
        jan.len(),
        1,
        "a newline in payee must not inject extra transactions; got {}",
        jan.len()
    );
    let injected = store2.export_transactions(Some(2099), Some(12)).unwrap();
    assert!(
        injected.is_empty(),
        "the INJECTED 2099 transaction must not exist"
    );
}

#[test]
fn add_transaction_rejects_newline_in_account_names() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), minimal_toml()).unwrap();
    fs::write(dir.path().join("accounts.journal"), DECLARED_ACCOUNTS_JOURNAL).unwrap();

    let mut store = GleanStore::from_dir(dir.path()).unwrap();
    let res = store.add_transaction(
        NaiveDate::from_ymd_opt(2026, 1, 5).unwrap(),
        "ok",
        dec!(5),
        "assets:evil\nequity:x  $1\n    a:b", // newline in account name
        "expenses:food:groceries",
        None,
    );
    assert!(
        res.is_err(),
        "add_transaction must reject a newline-bearing account name (journal injection)"
    );
}

#[test]
fn add_transaction_persists_notes_to_journal() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), minimal_toml()).unwrap();
    fs::write(dir.path().join("accounts.journal"), DECLARED_ACCOUNTS_JOURNAL).unwrap();

    let mut store = GleanStore::from_dir(dir.path()).unwrap();
    let id = store
        .add_transaction(
            NaiveDate::from_ymd_opt(2026, 1, 5).unwrap(),
            "Coffee",
            dec!(4),
            "assets:checking:chase",
            "expenses:food:groceries",
            Some("tip for barista"),
        )
        .unwrap();

    // Reopen so the journal is re-parsed — a note only survives if it was
    // written to the journal (not just the SQLite cache).
    let store2 = GleanStore::from_dir(dir.path()).unwrap();
    let txs = store2.export_transactions(Some(2026), Some(1)).unwrap();
    let tx = txs.iter().find(|t| t.id == id).expect("transaction present");
    assert_eq!(
        tx.notes.as_deref(),
        Some("tip for barista"),
        "the note must round-trip through the journal, not vanish on reparse"
    );
}

#[test]
fn set_notes_persists_memo_and_survives_reparse() {
    use glean_core::store::GleanStore;
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("glean.toml"),
        "[tithing]\nbase_accounts=[\"income:salary\"]\nexclude_accounts=[]\nrate=0.10\n[sync]\njournal_dir=\".\"\ncache_path=\":memory:\"\n").unwrap();
    let journal = "2026-04-15 * Sample Diner\n    ; glean-id: 8e3c0000-0000-4000-a000-000000000009\n    expenses:food:restaurants        $20.50\n    assets:checking:test            -$20.50\n";
    std::fs::write(dir.path().join("m.journal"), journal).unwrap();
    let tx_id: uuid::Uuid = "8e3c0000-0000-4000-a000-000000000009".parse().unwrap();

    let mut store = GleanStore::from_dir(dir.path()).unwrap();
    store.set_notes(tx_id, "dinner with the neighbors").unwrap();

    // in-memory cache reflects it immediately
    let tx = store.export_transactions(Some(2026), None).unwrap()
        .into_iter().find(|t| t.id == tx_id).unwrap();
    assert_eq!(tx.notes.as_deref(), Some("dinner with the neighbors"));

    // journal is the source of truth: a fresh store (reparse) still has it
    let store2 = GleanStore::from_dir(dir.path()).unwrap();
    let tx2 = store2.export_transactions(Some(2026), None).unwrap()
        .into_iter().find(|t| t.id == tx_id).unwrap();
    assert_eq!(tx2.notes.as_deref(), Some("dinner with the neighbors"));

    // the comment is literally in the journal
    let content = std::fs::read_to_string(dir.path().join("m.journal")).unwrap();
    assert!(content.contains("; glean-notes: dinner with the neighbors"), "journal:\n{content}");
}

#[test]
fn set_notes_empty_string_round_trips_as_empty() {
    use glean_core::store::GleanStore;
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("glean.toml"),
        "[tithing]\nbase_accounts=[\"income:salary\"]\nexclude_accounts=[]\nrate=0.10\n[sync]\njournal_dir=\".\"\ncache_path=\":memory:\"\n").unwrap();
    let journal = "2026-04-15 * Sample Diner\n    ; glean-id: 8e3c0000-0000-4000-a000-000000000011\n    ; glean-notes: had a note\n    expenses:food:restaurants        $20.50\n    assets:checking:test            -$20.50\n";
    std::fs::write(dir.path().join("m.journal"), journal).unwrap();
    let tx_id: uuid::Uuid = "8e3c0000-0000-4000-a000-000000000011".parse().unwrap();

    let mut store = GleanStore::from_dir(dir.path()).unwrap();
    store.set_notes(tx_id, "").unwrap();

    // fresh reparse: journal is the source of truth
    let store2 = GleanStore::from_dir(dir.path()).unwrap();
    let tx2 = store2.export_transactions(Some(2026), None).unwrap()
        .into_iter().find(|t| t.id == tx_id).unwrap();
    assert_eq!(tx2.notes.as_deref(), Some(""), "empty note must persist as empty across reparse, not vanish");
}

#[test]
fn set_notes_replaces_existing_memo_without_duplicating() {
    use glean_core::store::GleanStore;
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("glean.toml"),
        "[tithing]\nbase_accounts=[\"income:salary\"]\nexclude_accounts=[]\nrate=0.10\n[sync]\njournal_dir=\".\"\ncache_path=\":memory:\"\n").unwrap();
    let journal = "2026-04-15 * Sample Diner\n    ; glean-id: 8e3c0000-0000-4000-a000-000000000010\n    ; glean-notes: first note\n    expenses:food:restaurants        $20.50\n    assets:checking:test            -$20.50\n";
    std::fs::write(dir.path().join("m.journal"), journal).unwrap();
    let tx_id: uuid::Uuid = "8e3c0000-0000-4000-a000-000000000010".parse().unwrap();

    let mut store = GleanStore::from_dir(dir.path()).unwrap();
    store.set_notes(tx_id, "second note").unwrap();

    let content = std::fs::read_to_string(dir.path().join("m.journal")).unwrap();
    assert_eq!(content.matches("glean-notes:").count(), 1, "must replace, not duplicate:\n{content}");
    assert!(content.contains("; glean-notes: second note"));
    assert!(!content.contains("first note"));
}

#[test]
fn set_notes_trims_so_cache_and_journal_agree() {
    use glean_core::store::GleanStore;
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("glean.toml"),
        "[tithing]\nbase_accounts=[\"income:salary\"]\nexclude_accounts=[]\nrate=0.10\n[sync]\njournal_dir=\".\"\ncache_path=\":memory:\"\n").unwrap();
    let journal = "2026-04-15 * Sample Diner\n    ; glean-id: 8e3c0000-0000-4000-a000-000000000012\n    expenses:food:restaurants        $20.50\n    assets:checking:test            -$20.50\n";
    std::fs::write(dir.path().join("m.journal"), journal).unwrap();
    let tx_id: uuid::Uuid = "8e3c0000-0000-4000-a000-000000000012".parse().unwrap();

    let mut store = GleanStore::from_dir(dir.path()).unwrap();
    store.set_notes(tx_id, "  padded memo  ").unwrap();

    let live = store.export_transactions(Some(2026), None).unwrap()
        .into_iter().find(|t| t.id == tx_id).unwrap().notes;
    let reparsed = GleanStore::from_dir(dir.path()).unwrap()
        .export_transactions(Some(2026), None).unwrap()
        .into_iter().find(|t| t.id == tx_id).unwrap().notes;

    assert_eq!(live.as_deref(), Some("padded memo"), "live cache must be trimmed");
    assert_eq!(reparsed.as_deref(), Some("padded memo"), "reparse must be trimmed");
    assert_eq!(live, reparsed, "cache and journal must agree");
}

// ── A:A-STORE-1 — appending to a journal that does not end in a newline ────────

#[test]
fn a_store_1_add_transaction_to_journal_without_trailing_newline() {
    // Report A:A-STORE-1: the importer's writer used `OpenOptions::append` with
    // no separator handling, so a journal whose last byte is not `\n` (a
    // hand-edited file, a truncated copy) had the new transaction's header line
    // glued onto the previous posting: `…  -$50.002026-01-20 ! Coffee`. Every
    // later glean command in that directory then failed to parse the file.
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), minimal_toml()).unwrap();
    fs::write(dir.path().join("accounts.journal"), DECLARED_ACCOUNTS_JOURNAL).unwrap();
    fs::create_dir_all(dir.path().join("2026")).unwrap();
    let journal = dir.path().join("2026").join("01-january.journal");
    // Note the missing final newline — this is the whole repro.
    fs::write(
        &journal,
        "2026-01-10 * Rent\n    ; glean-id: 33333333-3333-4333-b333-333333333333\n    expenses:rent                                  $50.00\n    assets:checking:chase                         -$50.00",
    )
    .unwrap();

    let mut store = GleanStore::from_dir(dir.path()).unwrap();
    store
        .add_transaction(
            NaiveDate::from_ymd_opt(2026, 1, 20).unwrap(),
            "Coffee",
            dec!(4.50),
            "assets:checking:chase",
            "expenses:food",
            None,
        )
        .unwrap();

    let text = fs::read_to_string(&journal).unwrap();
    assert!(
        !text.contains("-$50.002026-01-20"),
        "the new header line was glued onto the previous posting:\n{text}"
    );

    // Reopen from disk so the journal is actually re-parsed.
    let store2 = GleanStore::from_dir(dir.path()).unwrap();
    let jan = store2.export_transactions(Some(2026), Some(1)).unwrap();
    assert_eq!(
        jan.len(),
        2,
        "both the pre-existing and the new transaction must survive the append; got {}",
        jan.len()
    );
}

// ── A:A-STORE-4 — a directory named `*.journal` bricked the data dir ──────────
//
// `collect_journal_files` / `collect_account_files` filtered on the entry's
// *name* only, so a directory whose name ends in `.journal` was handed to
// `parse_journal_file` and every command in that data dir died with
// "IO error: Is a directory (os error 21)" — no path, nothing to act on.

#[test]
fn a_store_4_directory_named_journal_is_not_parsed() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), minimal_toml()).unwrap();
    fs::write(dir.path().join("accounts.journal"), DECLARED_ACCOUNTS_JOURNAL).unwrap();
    fs::create_dir_all(dir.path().join("2026")).unwrap();
    fs::write(dir.path().join("2026").join("03-march.journal"), OBSERVED_JOURNAL).unwrap();

    // The thing a user creates when archiving: a directory, not a file.
    fs::create_dir_all(dir.path().join("2026").join("archive.journal")).unwrap();

    let store = GleanStore::from_dir(dir.path())
        .expect("a directory named *.journal must be skipped, not parsed");
    let txns = store.export_transactions(Some(2026), Some(3)).unwrap();
    assert_eq!(txns.len(), 1, "the real journal must still be read");
}

#[test]
fn a_store_4_directory_named_accounts_journal_is_not_parsed() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), minimal_toml()).unwrap();
    fs::write(dir.path().join("accounts.journal"), DECLARED_ACCOUNTS_JOURNAL).unwrap();
    fs::create_dir_all(dir.path().join("2026")).unwrap();
    fs::create_dir_all(dir.path().join("2026").join("accounts.journal")).unwrap();

    let store = GleanStore::from_dir(dir.path())
        .expect("a directory named accounts.journal must be skipped, not parsed");
    let accounts = store.list_accounts().unwrap();
    assert!(accounts.iter().any(|a| a == "assets:checking:chase"));
}

#[test]
#[cfg(unix)]
fn a_store_4_symlinked_journal_is_still_collected() {
    // Guards the fix against over-correction: `WalkDir` does not follow links,
    // so `file_type()` on a symlinked journal reports `is_symlink()`, and a
    // filter written as `is_file()` would silently drop it. `fs_util` was taught
    // to write through symlinks (A:A-FSUTIL-1); the read path must match.
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), minimal_toml()).unwrap();
    fs::write(dir.path().join("accounts.journal"), DECLARED_ACCOUNTS_JOURNAL).unwrap();

    let real = dir.path().join("real-march.txt");
    fs::write(&real, OBSERVED_JOURNAL).unwrap();
    fs::create_dir_all(dir.path().join("2026")).unwrap();
    std::os::unix::fs::symlink(&real, dir.path().join("2026").join("03-march.journal")).unwrap();

    let store = GleanStore::from_dir(dir.path()).unwrap();
    let txns = store.export_transactions(Some(2026), Some(3)).unwrap();
    assert_eq!(txns.len(), 1, "a symlinked journal must still be read");
}

#[test]
#[cfg(unix)]
fn a_store_4_symlink_to_a_directory_named_journal_is_skipped() {
    // The hole the first A:A-STORE-4 fix left open. `WalkDir` does not follow
    // symlinks, so `DirEntry::file_type()` on a link pointing at a directory
    // reports `is_symlink()` — `is_dir()` is false and the entry sailed
    // straight through the guard into `parse_journal_file`, which died with
    // the original `IO error: Is a directory`. The predicate has to stat the
    // *target*, not the link.
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), minimal_toml()).unwrap();
    fs::write(dir.path().join("accounts.journal"), DECLARED_ACCOUNTS_JOURNAL).unwrap();
    fs::create_dir_all(dir.path().join("2026")).unwrap();
    fs::write(dir.path().join("2026").join("03-march.journal"), OBSERVED_JOURNAL).unwrap();

    // An archive folder somewhere else, reached through a link that happens to
    // be named like a journal — what a "keep the old years out of the way"
    // shuffle leaves behind.
    let archive = dir.path().join("archive");
    fs::create_dir_all(&archive).unwrap();
    std::os::unix::fs::symlink(&archive, dir.path().join("2026").join("old.journal")).unwrap();

    let store = GleanStore::from_dir(dir.path())
        .expect("a symlink to a directory named *.journal must be skipped, not parsed");
    let txns = store.export_transactions(Some(2026), Some(3)).unwrap();
    assert_eq!(txns.len(), 1, "the real journal must still be read");
}

#[test]
#[cfg(unix)]
fn a_store_4_symlink_to_a_directory_named_accounts_journal_is_skipped() {
    // Same hole in the second collector — `collect_account_files` matches on
    // the name alone, so a link named `accounts.journal` pointing at a folder
    // reached `parse_journal_file` the same way.
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), minimal_toml()).unwrap();
    fs::write(dir.path().join("accounts.journal"), DECLARED_ACCOUNTS_JOURNAL).unwrap();
    fs::create_dir_all(dir.path().join("2026")).unwrap();

    let archive = dir.path().join("archive-accounts");
    fs::create_dir_all(&archive).unwrap();
    std::os::unix::fs::symlink(
        &archive,
        dir.path().join("2026").join("accounts.journal"),
    ).unwrap();

    let store = GleanStore::from_dir(dir.path())
        .expect("a symlink to a directory named accounts.journal must be skipped, not parsed");
    let accounts = store.list_accounts().unwrap();
    assert!(accounts.iter().any(|a| a == "assets:checking:chase"));
}

// ── A-PARSER-1: the store surfaces the double-elided rejection ──────────────

/// A transaction with two amount-less postings is ambiguous; the parser now
/// refuses it the way hledger does. This is the user-facing half: the refusal
/// must reach `GleanStore::from_dir` — the one entry point every command goes
/// through — carrying the journal that needs editing, not be swallowed into a
/// quietly wrong balance.
#[test]
fn a_parser_1_store_surfaces_the_double_elided_rejection() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), minimal_toml()).unwrap();
    fs::write(
        dir.path().join("march.journal"),
        "2026-03-05 * Split Grocery Run\n\
         \x20   ; glean-id: 33333333-3333-4333-8333-333333333333\n\
         \x20   expenses:food:groceries                         $50.00\n\
         \x20   assets:checking:chase                          -$30.00\n\
         \x20   assets:cash\n\
         \x20   liabilities:credit:amex\n",
    )
    .unwrap();

    let err = match GleanStore::from_dir(dir.path()) {
        Ok(_) => panic!("from_dir must refuse a transaction with two amount-less postings"),
        Err(e) => e,
    };
    let rendered = err.to_string();
    assert!(
        matches!(err, GleanError::ParseError { .. }),
        "expected a ParseError, got {rendered}"
    );
    assert!(
        rendered.contains("march.journal"),
        "the error must name the journal to edit; got {rendered}"
    );
    assert!(
        rendered.contains("more than one posting with no amount"),
        "the error must say what is wrong; got {rendered}"
    );
}

// ── Report `A:A-STORE-3b` — update_config wrote glean.toml before it checked it ──
//
// `update_config` patched the file, then re-parsed it. Anything the load path
// refuses therefore reached disk first: the app could write a `glean.toml` its
// own next `from_dir` will not open, and the only way back was a text editor.
// `A:A-STORE-3b` flagged it for `[currency] base`, `B:B-08` for a rule with an
// empty `payee_contains`, and `B:B-03` for an `[import.accounts]` value off the
// balance sheet — one hole, three ways in. The patched config is now built in
// memory and put through the whole load-time validator set before a byte is
// written; on rejection the file and `get_config()` are both untouched.

/// A store on a fresh temp dir carrying `minimal_toml()`, plus the bytes of its
/// `glean.toml` as they stand before the patch under test.
fn store_for_config_write() -> (tempfile::TempDir, GleanStore, Vec<u8>) {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), minimal_toml()).unwrap();
    fs::write(dir.path().join("accounts.journal"), DECLARED_ACCOUNTS_JOURNAL).unwrap();
    let store = GleanStore::from_dir(dir.path()).unwrap();
    let before = fs::read(dir.path().join("glean.toml")).unwrap();
    (dir, store, before)
}

/// The file must be byte-identical, the in-memory config must not have moved,
/// and the directory must still open — three separate ways to be bricked.
fn assert_config_untouched(dir: &tempfile::TempDir, store: &GleanStore, before: &[u8]) {
    let after = fs::read(dir.path().join("glean.toml")).unwrap();
    assert_eq!(
        after,
        before,
        "a rejected patch must not reach disk; glean.toml is now:\n{}",
        String::from_utf8_lossy(&after),
    );
    assert_eq!(store.get_config().currency.base, "USD", "in-memory config moved too");
    assert!(store.get_config().rules.is_empty(), "in-memory rules moved too");
    assert!(store.get_config().import.accounts.is_empty(), "in-memory import accounts moved too");
    GleanStore::from_dir(dir.path()).expect("the directory must still open after a rejected patch");
}

#[test]
fn a_store_3b_update_config_rejects_an_unsupported_currency_base_before_writing() {
    let (dir, mut store, before) = store_for_config_write();

    let err = store
        .update_config(&ConfigPatch {
            currency_base: Some("EUR".to_string()),
            ..Default::default()
        })
        .expect_err("a base currency glean cannot record must not be written");

    let msg = err.to_string();
    assert!(
        msg.contains("EUR") && msg.contains("USD"),
        "the error must name the rejected currency and the one glean supports; got {msg:?}"
    );
    assert_config_untouched(&dir, &store, &before);
}

#[test]
fn a_store_3b_update_config_rejects_an_empty_payee_contains_before_writing() {
    use glean_core::models::config::CategorizationRule;
    let (dir, mut store, before) = store_for_config_write();

    let err = store
        .update_config(&ConfigPatch {
            rules: Some(vec![CategorizationRule {
                payee_contains: Some(String::new()),
                payee_regex:    None,
                account:        "expenses:swept:everything".to_string(),
                direction:      None,
            }]),
            ..Default::default()
        })
        .expect_err("a rule that claims every transaction must not be written");

    assert_eq!(
        err.to_string(),
        "Config error: Rule for 'expenses:swept:everything' has an empty payee_contains",
    );
    assert_config_untouched(&dir, &store, &before);
}

/// The same hole reached through the API the GUI actually calls: "categorize
/// this payee" with an empty payee string.
#[test]
fn a_store_3b_add_categorization_rule_rejects_an_empty_payee_before_writing() {
    let (dir, mut store, before) = store_for_config_write();

    let err = store
        .add_categorization_rule("", "expenses:swept:everything", None)
        .expect_err("an empty payee must not be written as a catch-all rule");

    assert_eq!(
        err.to_string(),
        "Config error: Rule for 'expenses:swept:everything' has an empty payee_contains",
    );
    assert_config_untouched(&dir, &store, &before);
}

#[test]
fn a_store_3b_update_config_rejects_an_import_account_off_the_balance_sheet() {
    let (dir, mut store, before) = store_for_config_write();
    let mut accounts = std::collections::HashMap::new();
    accounts.insert("chase-checking".to_string(), "expenses:groceries".to_string());

    let err = store
        .update_config(&ConfigPatch {
            import_accounts: Some(accounts),
            ..Default::default()
        })
        .expect_err("an institution mapped outside the balance sheet must not be written");

    assert_eq!(
        err.to_string(),
        "Config error: Invalid account in [import.accounts] for 'chase-checking': \
         'expenses:groceries' — institution accounts must be under 'assets:' or 'liabilities:'",
    );
    assert_config_untouched(&dir, &store, &before);
}

/// The control: a patch the load path accepts still lands on disk and in memory.
#[test]
fn a_store_3b_a_valid_patch_still_writes() {
    let (dir, mut store, _before) = store_for_config_write();
    let mut accounts = std::collections::HashMap::new();
    accounts.insert("chase-checking".to_string(), "assets".to_string());

    store
        .update_config(&ConfigPatch {
            tithing_rate:    Some(dec!(0.15)),
            import_accounts: Some(accounts),
            ..Default::default()
        })
        .expect("a config the load path accepts must be written");

    assert_eq!(store.get_config().tithing.rate, dec!(0.15));
    assert_eq!(
        store.get_config().import.accounts.get("chase-checking").map(String::as_str),
        Some("assets"),
    );
    let on_disk = fs::read_to_string(dir.path().join("glean.toml")).unwrap();
    assert!(on_disk.contains(r#"rate = "0.15""#), "got:\n{on_disk}");
    assert!(on_disk.contains("assets"), "got:\n{on_disk}");
    GleanStore::from_dir(dir.path()).expect("what update_config writes, from_dir must open");
}

#[test]
fn void_config_defaults_to_empty_and_round_trips() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), minimal_toml()).unwrap();
    let store = GleanStore::from_dir(dir.path()).unwrap();
    assert!(store.get_config().void.keep_precedence.is_empty());

    fs::write(
        dir.path().join("glean.toml"),
        format!("{}\n[void]\nkeep_precedence = [\"assets:checking:x\"]\n", minimal_toml()),
    ).unwrap();
    let store = GleanStore::from_dir(dir.path()).unwrap();
    assert_eq!(store.get_config().void.keep_precedence, vec!["assets:checking:x".to_string()]);
}
