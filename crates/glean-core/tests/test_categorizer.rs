use glean_core::importer::categorizer::apply_rules;
use glean_core::models::config::CategorizationRule;
use glean_core::models::transaction::{Posting, Transaction};
use glean_core::store::GleanStore;
use chrono::NaiveDate;
use rust_decimal_macros::dec;
use std::fs;
use tempfile::tempdir;
use uuid::Uuid;

fn make_rule(payee_contains: &str, account: &str) -> CategorizationRule {
    CategorizationRule {
        payee_contains: Some(payee_contains.to_string()),
        payee_regex: None,
        account: account.to_string(),
        direction: None,
    }
}

fn make_tx(payee: &str, expense_account: &str) -> Transaction {
    Transaction {
        id: Uuid::new_v4(),
        date: NaiveDate::from_ymd_opt(2026, 3, 5).unwrap(),
        payee: payee.to_string(),
        description: None,
        reviewed: false,
        reviewed_by: None,
        transfer_pair: None,
        reimburses: None,
        import_source: None,
        import_file: None,
        import_line: None,
        import_batch: None,
        auto_categorized: false,
        notes: None,
        journal_file: String::new(),
        journal_line: 0,
        postings: vec![
            Posting {
                account: expense_account.to_string(),
                amount: dec!(125.50),
                currency: "USD".to_string(),
                tags: vec![],
                balance_assertion: None,
            },
            Posting {
                account: "liabilities:credit:chase-sapphire".to_string(),
                amount: dec!(-125.50),
                currency: "USD".to_string(),
                tags: vec![],
                balance_assertion: None,
            },
        ],
    }
}

fn make_income_tx(payee: &str) -> Transaction {
    Transaction {
        id: Uuid::new_v4(),
        date: NaiveDate::from_ymd_opt(2026, 3, 1).unwrap(),
        payee: payee.to_string(),
        description: None,
        reviewed: false,
        reviewed_by: None,
        transfer_pair: None,
        reimburses: None,
        import_source: None,
        import_file: None,
        import_line: None,
        import_batch: None,
        auto_categorized: false,
        notes: None,
        journal_file: String::new(),
        journal_line: 0,
        postings: vec![
            Posting {
                account: "assets:checking:chase".to_string(),
                amount: dec!(5000.00),
                currency: "USD".to_string(),
                tags: vec![],
                balance_assertion: None,
            },
            Posting {
                account: "income:uncategorized".to_string(),
                amount: dec!(-5000.00),
                currency: "USD".to_string(),
                tags: vec![],
                balance_assertion: None,
            },
        ],
    }
}

#[test]
fn payee_contains_case_insensitive_match() {
    let rules = vec![make_rule("GROCERMART", "expenses:food:groceries")];
    let mut txs = vec![make_tx("Grocermart Wholesale", "expenses:uncategorized")];
    apply_rules(&mut txs, &rules);
    assert_eq!(txs[0].postings[0].account, "expenses:food:groceries");
}

#[test]
fn no_match_leaves_uncategorized() {
    let rules = vec![make_rule("STREAMCO", "expenses:subscriptions")];
    let mut txs = vec![make_tx("Grocermart Wholesale", "expenses:uncategorized")];
    apply_rules(&mut txs, &rules);
    assert_eq!(txs[0].postings[0].account, "expenses:uncategorized");
}

#[test]
fn first_rule_wins() {
    let rules = vec![
        make_rule("GROCERMART", "expenses:food:groceries"),
        make_rule("GROCERMART", "expenses:shopping"),
    ];
    let mut txs = vec![make_tx("Grocermart Wholesale", "expenses:uncategorized")];
    apply_rules(&mut txs, &rules);
    assert_eq!(txs[0].postings[0].account, "expenses:food:groceries");
}

#[test]
fn direction_outflow_matches_expense_tx() {
    let rules = vec![CategorizationRule {
        payee_contains: Some("GROCERMART".to_string()),
        payee_regex: None,
        account: "expenses:food:groceries".to_string(),
        direction: Some("outflow".to_string()),
    }];
    let mut txs = vec![make_tx("Grocermart Wholesale", "expenses:uncategorized")];
    apply_rules(&mut txs, &rules);
    assert_eq!(txs[0].postings[0].account, "expenses:food:groceries");
}

#[test]
fn direction_outflow_does_not_match_income_tx() {
    let rules = vec![CategorizationRule {
        payee_contains: Some("PAYROLL".to_string()),
        payee_regex: None,
        account: "expenses:other".to_string(),
        direction: Some("outflow".to_string()),
    }];
    let mut txs = vec![make_income_tx("PAYROLL DIRECT DEPOSIT")];
    apply_rules(&mut txs, &rules);
    // income:uncategorized must stay — direction filter should have prevented the match
    assert_eq!(txs[0].postings[1].account, "income:uncategorized");
}

#[test]
fn direction_inflow_matches_income_tx() {
    let rules = vec![CategorizationRule {
        payee_contains: Some("PAYROLL".to_string()),
        payee_regex: None,
        account: "income:salary".to_string(),
        direction: Some("inflow".to_string()),
    }];
    let mut txs = vec![make_income_tx("PAYROLL DIRECT DEPOSIT")];
    apply_rules(&mut txs, &rules);
    assert_eq!(txs[0].postings[1].account, "income:salary");
}

#[test]
fn payee_regex_matches() {
    let rules = vec![CategorizationRule {
        payee_contains: None,
        payee_regex: Some("AMAZON|AMZN".to_string()),
        account: "expenses:shopping".to_string(),
        direction: None,
    }];
    let mut txs = vec![
        make_tx("AMAZON PRIME", "expenses:uncategorized"),
        make_tx("AMZN MKTPL", "expenses:uncategorized"),
    ];
    apply_rules(&mut txs, &rules);
    assert_eq!(txs[0].postings[0].account, "expenses:shopping");
    assert_eq!(txs[1].postings[0].account, "expenses:shopping");
}

#[test]
fn rule_without_matcher_is_ignored() {
    // A rule with neither payee_contains nor payee_regex must not match anything
    let rules = vec![CategorizationRule {
        payee_contains: None,
        payee_regex: None,
        account: "expenses:everything".to_string(),
        direction: None,
    }];
    let mut txs = vec![make_tx("Anything", "expenses:uncategorized")];
    apply_rules(&mut txs, &rules);
    assert_eq!(txs[0].postings[0].account, "expenses:uncategorized");
}

#[test]
fn payee_contains_and_payee_regex_both_must_match() {
    // Rule requires BOTH "AMAZON" substring AND "AMZN" regex — payee has "AMAZON" but not "AMZN"
    let rules = vec![CategorizationRule {
        payee_contains: Some("AMAZON".to_string()),
        payee_regex: Some("AMZN".to_string()),  // Does not match "AMAZON PRIME"
        account: "expenses:shopping".to_string(),
        direction: None,
    }];
    let mut txs = vec![make_tx("AMAZON PRIME", "expenses:uncategorized")];
    apply_rules(&mut txs, &rules);
    // Both must match — since regex fails, rule must not fire
    assert_eq!(txs[0].postings[0].account, "expenses:uncategorized");
}

#[test]
fn import_preview_applies_rules_from_config() {
    let dir = tempdir().unwrap();

    // Minimal glean.toml with a CORNER GROCERY rule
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

[[rules]]
payee_contains = "CORNER GROCERY"
account = "expenses:food:groceries"
"#,
    )
    .unwrap();

    let store = GleanStore::from_dir(dir.path()).unwrap();
    let preview = store
        .import_preview(std::path::Path::new(
            "tests/sample/import/chase_sapphire.csv",
        ))
        .unwrap();

    // chase_sapphire.csv has "CORNER GROCERY" — rule must match
    let grocery = preview
        .new_transactions
        .iter()
        .find(|tx| tx.payee.contains("CORNER GROCERY"))
        .expect("CORNER GROCERY transaction must be in preview");

    assert!(
        grocery.postings.iter().any(|p| p.account == "expenses:food:groceries"),
        "CORNER GROCERY should be auto-categorized to expenses:food:groceries"
    );
}

// ─── Report `B:B-08` — an empty `payee_contains` sweeps every transaction ─────
//
// `str::contains("")` is true for every string, so `payee_contains = ""` — an
// easy TOML typo — made one rule match every imported row and rewrite it to
// that rule's account. `validate_rules` only ever compiled the regex, so the
// config loaded without a word of complaint. An empty matcher is never what a
// user meant to write; it is rejected at load, the way an invalid regex is.

/// Write a minimal glean.toml carrying `rules_toml` and try to open the store.
fn load_store_with_rules(rules_toml: &str) -> (tempfile::TempDir, glean_core::error::Result<GleanStore>) {
    let dir = tempdir().unwrap();
    fs::write(
        dir.path().join("glean.toml"),
        format!(
            r#"
[tithing]
base_accounts = ["income:salary"]
exclude_accounts = []
rate = 0.10

[sync]
journal_dir = "."
cache_path = ":memory:"
{rules_toml}
"#
        ),
    )
    .unwrap();
    let store = GleanStore::from_dir(dir.path());
    (dir, store)
}

#[test]
fn b_08_empty_payee_contains_is_rejected_at_config_load() {
    let (_dir, store) = load_store_with_rules(
        r#"
[[rules]]
payee_contains = ""
account = "expenses:swept:everything"
"#,
    );

    let err = store.err().expect("an empty payee_contains must not load");
    assert_eq!(
        err.to_string(),
        "Config error: Rule for 'expenses:swept:everything' has an empty payee_contains",
    );
}

#[test]
fn b_08_whitespace_only_payee_contains_is_rejected_at_config_load() {
    let (_dir, store) = load_store_with_rules(
        r#"
[[rules]]
payee_contains = "   "
account = "expenses:swept:everything"
"#,
    );

    let err = store.err().expect("a whitespace-only payee_contains must not load");
    assert_eq!(
        err.to_string(),
        "Config error: Rule for 'expenses:swept:everything' has an empty payee_contains",
    );
}

#[test]
fn b_08_a_non_empty_payee_contains_still_loads() {
    let (_dir, store) = load_store_with_rules(
        r#"
[[rules]]
payee_contains = "CORNER GROCERY"
account = "expenses:food:groceries"
"#,
    );
    assert!(store.is_ok(), "an ordinary rule must still load");
}

// ─── Report `B:B-09` — a misspelled `direction` widens the rule ───────────────
//
// `rule_matches` lowercases `direction` and matches "inflow"/"outflow"; every
// other value fell through `_ => {}`, applying *no* filter. So a typo did not
// disable the rule, it widened it to both directions — and because the rule
// rewrites whichever `:uncategorized` leg exists, an inflow landed in an
// `expenses:` account carrying a negative amount. Validated at load; the
// `_ => {}` arm stays unreachable.

#[test]
fn b_09_misspelled_direction_is_rejected_at_config_load() {
    let (_dir, store) = load_store_with_rules(
        r#"
[[rules]]
payee_contains = "REFUND"
direction = "outlfow"
account = "expenses:shopping"
"#,
    );

    let err = store.err().expect("a misspelled direction must not load");
    assert_eq!(
        err.to_string(),
        "Config error: Invalid direction in [[rules]] for account 'expenses:shopping': \
         'outlfow' — expected 'inflow' or 'outflow'",
    );
}

#[test]
fn b_09_both_spellings_of_direction_still_load_in_any_case() {
    for value in ["inflow", "outflow", "Outflow", "INFLOW"] {
        let (_dir, store) = load_store_with_rules(&format!(
            r#"
[[rules]]
payee_contains = "REFUND"
direction = "{value}"
account = "expenses:shopping"
"#
        ));
        assert!(store.is_ok(), "direction = {value:?} must still load");
    }
}
