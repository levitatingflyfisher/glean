use glean_core::models::{
    account::{Account, GleanAccountFlags},
    transaction::{Posting, Transaction},
};
use rust_decimal_macros::dec;
use uuid::Uuid;

#[test]
fn transaction_has_expected_fields() {
    let id = Uuid::new_v4();
    let txn = Transaction {
        id,
        date: "2026-03-01".parse().unwrap(),
        payee: "Acme Corp".to_string(),
        description: None,
        reviewed: true,
        reviewed_by: Some("dad".to_string()),
        transfer_pair: None,
        reimburses: None,
        import_source: Some("manual".to_string()),
        import_file: None,
        import_line: None,
        auto_categorized: false,
        notes: None,
        journal_file: "simple.journal".to_string(),
        journal_line: 3,
        postings: vec![
            Posting {
                account: "assets:checking:chase".to_string(),
                amount: dec!(5000.00),
                currency: "USD".to_string(),
                tags: vec![],
            },
            Posting {
                account: "income:salary".to_string(),
                amount: dec!(-5000.00),
                currency: "USD".to_string(),
                tags: vec![],
            },
        ],
    };
    assert_eq!(txn.payee, "Acme Corp");
    assert_eq!(txn.postings.len(), 2);
    assert_eq!(txn.postings[0].amount, dec!(5000.00));
}

#[test]
fn account_flags_default_budgeted_and_trackable() {
    let acct = Account {
        name: "assets:checking:chase".to_string(),
        flags: GleanAccountFlags::default(),
        owner: None,
    };
    assert!(acct.flags.is_budgeted);
    assert!(acct.flags.is_trackable);
}

use glean_core::parser::metadata::{parse_glean_comment, parse_posting_tags, GleanMeta};

#[test]
fn parses_reviewed_true() {
    let meta = parse_glean_comment("    ; glean-reviewed: true").unwrap();
    assert_eq!(meta, GleanMeta::Reviewed(true));
}

#[test]
fn parses_reviewed_false() {
    let meta = parse_glean_comment("    ; glean-reviewed: false").unwrap();
    assert_eq!(meta, GleanMeta::Reviewed(false));
}

#[test]
fn parses_glean_id() {
    let line = "    ; glean-id: 00000000-0000-4000-a000-000000000001";
    let meta = parse_glean_comment(line).unwrap();
    let expected_id: uuid::Uuid = "00000000-0000-4000-a000-000000000001".parse().unwrap();
    assert_eq!(meta, GleanMeta::Id(expected_id));
}

#[test]
fn parses_transfer_pair() {
    let line = "    ; glean-transfer-pair: aaaaaaaa-bbbb-4ccc-dddd-eeeeeeeeeeee";
    let meta = parse_glean_comment(line).unwrap();
    let expected: uuid::Uuid = "aaaaaaaa-bbbb-4ccc-dddd-eeeeeeeeeeee".parse().unwrap();
    assert_eq!(meta, GleanMeta::TransferPair(expected));
}

#[test]
fn parses_import_source() {
    let meta = parse_glean_comment("    ; glean-import-source: chase-checking-csv").unwrap();
    assert_eq!(meta, GleanMeta::ImportSource("chase-checking-csv".to_string()));
}

#[test]
fn parses_auto_categorized() {
    let meta = parse_glean_comment("    ; glean-auto-categorized: true").unwrap();
    assert_eq!(meta, GleanMeta::AutoCategorized(true));
}

#[test]
fn returns_none_for_non_glean_comment() {
    assert!(parse_glean_comment("    ; some other comment").is_none());
    assert!(parse_glean_comment("    expenses:food:groceries  $125.50").is_none());
}

#[test]
fn parses_posting_tags_from_inline_comment() {
    let tags = parse_posting_tags("    expenses:food:groceries  $125.50  ; kid:robin, impulse");
    assert_eq!(tags, vec!["kid:robin".to_string(), "impulse".to_string()]);
}

use glean_core::parser::{accounts::parse_accounts_file, config::parse_config_file};
use glean_core::parser::journal::parse_journal_file;
use std::path::Path;

#[test]
fn parses_simple_journal_transaction_count() {
    let path = Path::new("tests/sample/simple.journal");
    let txns = parse_journal_file(path).unwrap();
    assert_eq!(txns.len(), 4);
}

#[test]
fn parses_payroll_transaction_correctly() {
    let path = Path::new("tests/sample/simple.journal");
    let txns = parse_journal_file(path).unwrap();
    let payroll = &txns[0];

    assert_eq!(payroll.payee, "Sample Employer Payroll");
    assert!(payroll.reviewed);
    assert_eq!(payroll.reviewed_by, Some("parent".to_string()));
    assert_eq!(payroll.postings.len(), 2);
    assert_eq!(payroll.postings[0].account, "assets:checking:example-bank");
    assert_eq!(payroll.postings[0].amount, dec!(4000.00));
    assert_eq!(payroll.postings[1].account, "income:salary");
    assert_eq!(payroll.postings[1].amount, dec!(-4000.00));
}

#[test]
fn parses_unreviewed_with_auto_categorized_flag() {
    let path = Path::new("tests/sample/simple.journal");
    let txns = parse_journal_file(path).unwrap();
    let grocery = &txns[1];

    assert_eq!(grocery.payee, "Corner Grocery");
    assert!(!grocery.reviewed);
    assert!(grocery.auto_categorized);
    assert_eq!(grocery.postings[0].account, "expenses:food:groceries");
}

#[test]
fn parses_transfer_pair_uuid() {
    let path = Path::new("tests/sample/simple.journal");
    let txns = parse_journal_file(path).unwrap();
    let expected: uuid::Uuid = "10000000-0000-4000-8000-0000000000aa".parse().unwrap();
    assert_eq!(txns[2].transfer_pair, Some(expected));
}

#[test]
fn parses_glean_id_as_uuid() {
    let path = Path::new("tests/sample/simple.journal");
    let txns = parse_journal_file(path).unwrap();
    let expected: uuid::Uuid = "10000000-0000-4000-8000-000000000001".parse().unwrap();
    assert_eq!(txns[0].id, expected);
}

#[test]
fn parses_glean_toml_tithing_config() {
    let config = parse_config_file(Path::new("tests/sample/glean.toml")).unwrap();
    assert_eq!(config.tithing.rate, 0.10);
    assert!(config.tithing.base_accounts.contains(&"income:salary".to_string()));
    assert!(config.tithing.exclude_accounts.contains(&"expenses:taxes".to_string()));
}

#[test]
fn parses_accounts_journal_flags() {
    let accounts = parse_accounts_file(Path::new("tests/sample/accounts.journal")).unwrap();
    assert_eq!(accounts.len(), 3);

    let retirement = accounts.iter().find(|a| a.name == "assets:retirement:sample-401k").unwrap();
    assert!(!retirement.flags.is_budgeted);
    assert!(retirement.flags.is_trackable);
    assert_eq!(retirement.owner, Some("parent".to_string()));

    let checking = accounts.iter().find(|a| a.name == "assets:checking:example-bank").unwrap();
    assert!(checking.flags.is_budgeted);
}

// ── Envelope config parsing ───────────────────────────────────────────────

/// Write the given TOML text to a tempfile and return (tempdir, path).
/// Keeps the tempdir alive for the caller's lifetime.
fn write_envelope_toml(body: &str) -> (tempfile::TempDir, std::path::PathBuf) {
    use std::fs;
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("glean.toml");
    fs::write(&p, body).unwrap();
    (dir, p)
}

#[test]
fn parse_envelope_section_roundtrip() {
    let body = r#"
[tithing]
base_accounts = ["income:salary"]
exclude_accounts = []
rate = 0.10

[sync]
journal_dir = "."
cache_path  = ":memory:"

[[envelope]]
name            = "Food"
accounts        = ["expenses:food:groceries", "expenses:food:restaurants"]
default_monthly = "600.00"
rollover        = true

[[envelope]]
name            = "Gas"
accounts        = ["expenses:transportation:gas"]
default_monthly = "200.00"
rollover        = false
"#;
    let (_d, p) = write_envelope_toml(body);
    let cfg = parse_config_file(&p).unwrap();
    assert_eq!(cfg.envelopes.len(), 2);
    assert_eq!(cfg.envelopes[0].name, "Food");
    assert_eq!(cfg.envelopes[0].accounts.len(), 2);
    assert_eq!(cfg.envelopes[0].default_monthly, "600.00");
    assert!(cfg.envelopes[0].rollover);
    assert_eq!(cfg.envelopes[1].name, "Gas");
    assert!(!cfg.envelopes[1].rollover);
}

#[test]
fn parse_envelope_missing_rollover_defaults_true() {
    let body = r#"
[tithing]
base_accounts = ["income:salary"]
exclude_accounts = []
rate = 0.10

[sync]
journal_dir = "."
cache_path  = ":memory:"

[[envelope]]
name            = "Dining Out"
accounts        = ["expenses:food:restaurants"]
default_monthly = "150.00"
"#;
    let (_d, p) = write_envelope_toml(body);
    let cfg = parse_config_file(&p).unwrap();
    assert_eq!(cfg.envelopes.len(), 1);
    assert!(cfg.envelopes[0].rollover, "missing rollover must default to true");
}

#[test]
fn parse_envelope_allocations_keyed_by_month() {
    let body = r#"
[tithing]
base_accounts = ["income:salary"]
exclude_accounts = []
rate = 0.10

[sync]
journal_dir = "."
cache_path  = ":memory:"

[[envelope]]
name            = "Food"
accounts        = ["expenses:food"]
default_monthly = "600.00"
rollover        = true

[envelope_allocations."2026-04"]
Food = "650.00"

[envelope_allocations."2026-05"]
Food = "700.00"
"#;
    let (_d, p) = write_envelope_toml(body);
    let cfg = parse_config_file(&p).unwrap();
    let april = cfg.envelope_allocations.allocations.get("2026-04").unwrap();
    assert_eq!(april.get("Food").map(String::as_str), Some("650.00"));
    let may = cfg.envelope_allocations.allocations.get("2026-05").unwrap();
    assert_eq!(may.get("Food").map(String::as_str), Some("700.00"));
}

#[test]
fn elided_posting_is_kept_and_auto_balanced() {
    // Standard hledger/ledger auto-balancing syntax: a posting with no amount
    // takes whatever balances the transaction to zero. It must NOT be dropped —
    // dropping it leaves the transaction unbalanced and the account's cached
    // balance wrong.
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("elided.journal");
    std::fs::write(
        &path,
        "2026-01-01 * Groceries\n    expenses:food    $50.00\n    assets:checking\n",
    )
    .unwrap();

    let txns = parse_journal_file(&path).unwrap();
    assert_eq!(txns.len(), 1);
    let t = &txns[0];
    assert_eq!(t.postings.len(), 2, "the elided posting must be kept, not dropped");
    let sum = t.postings.iter().fold(dec!(0), |acc, p| acc + p.amount);
    assert_eq!(sum, dec!(0), "the transaction must balance to zero");
    let checking = t
        .postings
        .iter()
        .find(|p| p.account == "assets:checking")
        .expect("assets:checking posting must exist");
    assert_eq!(checking.amount, dec!(-50.00), "elided posting balances to -$50");
}
