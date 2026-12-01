//! Tests for the generic column-mapping CSV parser (`parsers::generic`).
//!
//! These exercise the user-configurable parser used when Glean's built-in
//! institution auto-detection fails. The user provides column names, a date
//! format, and a sign convention via `[[import.custom_parser]]` in glean.toml.

use chrono::NaiveDate;
use glean_core::importer::parsers::generic::parse_csv_with_config;
use glean_core::models::config::CustomParserConfig;
use rust_decimal_macros::dec;

fn d(y: i32, m: u32, day: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(y, m, day).unwrap()
}

/// Factory for a well-formed single-amount-column config. Tests mutate from here.
fn amount_col_config() -> CustomParserConfig {
    CustomParserConfig {
        slug:              "my-cu".to_string(),
        display_name:      "My Credit Union".to_string(),
        filename_pattern:  None,
        header_contains:   vec![],
        account:           "assets:checking:mycu".to_string(),
        date_column:       "Transaction Date".to_string(),
        date_format:       "%Y-%m-%d".to_string(),
        amount_column:     Some("Amount".to_string()),
        debit_column:      None,
        credit_column:     None,
        payee_column:      "Description".to_string(),
        description_column: None,
        sign_convention:   "bank_positive_outflow".to_string(),
        currency:          None,
        skip_rows:         0,
    }
}

#[test]
fn generic_happy_path_with_amount_column() {
    let csv = "\
Transaction Date,Description,Amount
2026-03-01,GROCERMART,125.50
2026-03-02,PAYROLL,-5000.00
";
    let config = amount_col_config();
    let records = parse_csv_with_config(csv, &config).unwrap();
    assert_eq!(records.len(), 2);
    // bank_positive_outflow: values pass through unchanged
    assert_eq!(records[0].amount, dec!(125.50));
    assert_eq!(records[0].payee,  "GROCERMART");
    assert_eq!(records[0].date,   d(2026, 3, 1));
    assert_eq!(records[1].amount, dec!(-5000.00));
}

#[test]
fn generic_happy_path_with_debit_credit_columns() {
    let csv = "\
Date,Description,Debit,Credit
2026-03-01,GROCERMART,125.50,
2026-03-02,PAYROLL,,5000.00
";
    let mut config = amount_col_config();
    config.date_column    = "Date".to_string();
    config.amount_column  = None;
    config.debit_column   = Some("Debit".to_string());
    config.credit_column  = Some("Credit".to_string());
    // sign_convention is ignored for debit/credit — debit is always outflow.
    let records = parse_csv_with_config(csv, &config).unwrap();
    assert_eq!(records.len(), 2);
    // Outflow: positive ImportRecord.amount
    assert_eq!(records[0].amount, dec!(125.50));
    // Inflow: negative ImportRecord.amount
    assert_eq!(records[1].amount, dec!(-5000.00));
}

#[test]
fn generic_both_debit_and_credit_nonzero_is_error() {
    // A row with BOTH debit AND credit columns non-empty and non-zero is
    // ambiguous — silently netting them (debit - credit) used to produce
    // a bogus $0 or wrong-direction import. The parser must reject the row.
    let csv = "\
Date,Description,Debit,Credit
2026-03-01,WEIRD ROW,50.00,30.00
";
    let mut config = amount_col_config();
    config.date_column    = "Date".to_string();
    config.amount_column  = None;
    config.debit_column   = Some("Debit".to_string());
    config.credit_column  = Some("Credit".to_string());
    let result = parse_csv_with_config(csv, &config);
    assert!(result.is_err(), "both non-zero debit and credit must error");
    match result.unwrap_err() {
        glean_core::error::GleanError::CsvError(msg) => {
            assert!(msg.contains("row 2") || msg.contains("both"),
                    "expected CsvError mentioning the row and ambiguity, got: {msg}");
        }
        other => panic!("expected CsvError, got {:?}", other),
    }
}

#[test]
fn generic_both_debit_and_credit_with_zero_is_allowed() {
    // Many banks emit "50.00" in debit and "0.00" in credit (explicit zero
    // rather than blank). That's still unambiguous — treat it as debit-only.
    let csv = "\
Date,Description,Debit,Credit
2026-03-01,GROCERMART,50.00,0.00
2026-03-02,DEPOSIT,0.00,5000.00
";
    let mut config = amount_col_config();
    config.date_column    = "Date".to_string();
    config.amount_column  = None;
    config.debit_column   = Some("Debit".to_string());
    config.credit_column  = Some("Credit".to_string());
    let records = parse_csv_with_config(csv, &config).unwrap();
    assert_eq!(records.len(), 2);
    assert_eq!(records[0].amount, dec!(50.00));
    assert_eq!(records[1].amount, dec!(-5000.00));
}

#[test]
fn generic_sign_convention_bank_positive_inflow_negates() {
    // bank_positive_inflow: CSV +5000 = deposit, -127 = charge.
    // ImportRecord convention: outflow positive. So we negate everything.
    let csv = "\
Transaction Date,Description,Amount
2026-03-01,GROCERMART,-125.50
2026-03-02,PAYROLL,5000.00
";
    let mut config = amount_col_config();
    config.sign_convention = "bank_positive_inflow".to_string();
    let records = parse_csv_with_config(csv, &config).unwrap();
    // -125.50 in CSV = outflow. Negated: +125.50 in ImportRecord.
    assert_eq!(records[0].amount, dec!(125.50));
    // +5000 in CSV = inflow. Negated: -5000 in ImportRecord.
    assert_eq!(records[1].amount, dec!(-5000.00));
}

#[test]
fn generic_sign_convention_bank_positive_outflow_passes_through() {
    // bank_positive_outflow (aka cc_positive_charge): charges positive, payments negative.
    // ImportRecord uses the same convention — pass-through.
    let csv = "\
Transaction Date,Description,Amount
2026-03-01,GROCERMART,125.50
2026-03-02,PAYMENT RECEIVED,-5000.00
";
    let mut config = amount_col_config();
    config.sign_convention = "cc_positive_charge".to_string();
    let records = parse_csv_with_config(csv, &config).unwrap();
    assert_eq!(records[0].amount, dec!(125.50));
    assert_eq!(records[1].amount, dec!(-5000.00));
}

#[test]
fn generic_quoted_fields_with_commas() {
    let csv = "\
Transaction Date,Description,Amount
2026-03-01,\"GREEN MARKET, MARKET #123\",45.50
";
    let config = amount_col_config();
    let records = parse_csv_with_config(csv, &config).unwrap();
    assert_eq!(records.len(), 1);
    assert_eq!(records[0].payee,  "GREEN MARKET, MARKET #123");
    assert_eq!(records[0].amount, dec!(45.50));
}

#[test]
fn generic_currency_prefixed_amounts() {
    // Some banks prefix `$` and use thousands separators.
    let csv = "\
Transaction Date,Description,Amount
2026-03-01,GROCERMART,\"$1,250.50\"
2026-03-02,BIG REFUND,-$200.00
";
    let config = amount_col_config();
    let records = parse_csv_with_config(csv, &config).unwrap();
    assert_eq!(records[0].amount, dec!(1250.50));
    assert_eq!(records[1].amount, dec!(-200.00));
}

#[test]
fn generic_skip_rows_for_notice_banner() {
    // Some banks prepend informational rows before the header.
    let csv = "\
Thank you for banking with us!
Please review carefully.
Transaction Date,Description,Amount
2026-03-01,GROCERMART,125.50
";
    let mut config = amount_col_config();
    config.skip_rows = 2;  // Skip the 2 banner lines; line 3 is now the header.
    let records = parse_csv_with_config(csv, &config).unwrap();
    assert_eq!(records.len(), 1);
    assert_eq!(records[0].payee, "GROCERMART");
}

#[test]
fn b_20_generic_numbers_rows_against_the_original_file() {
    // B-20: the generic parser strips `skip_rows` banner lines before parsing,
    // so both of its numbers have to be mapped back onto the file the user has
    // — and they are different numbers. The blank line is what separates them:
    // the second CORNER GROCERY/TARGET row is the 5th *record* of the original file and
    // sits on its 6th *line*.
    let csv = "\
Thank you for banking with us!
Please review carefully.
Transaction Date,Description,Amount
2026-03-01,CORNER GROCERY,125.00

2026-03-02,TARGET,50.00
";
    let mut config = amount_col_config();
    config.skip_rows = 2;
    let records = parse_csv_with_config(csv, &config).unwrap();
    assert_eq!(records.len(), 2);

    assert_eq!(records[0].payee, "CORNER GROCERY");
    assert_eq!(records[0].raw_row, 4);
    assert_eq!(records[0].source_line, 4);

    assert_eq!(records[1].payee, "TARGET");
    assert_eq!(records[1].raw_row, 5, "the 5th row of the original file");
    assert_eq!(records[1].source_line, 6, "but its 6th physical line");
}

#[test]
fn b_20_generic_row_errors_quote_the_record_number() {
    // The other half of the pair: `row {n}` in a parse error stays the record
    // number counted against the original file, banner rows included.
    let csv = "\
Thank you for banking with us!
Please review carefully.
Transaction Date,Description,Amount
2026-03-01,CORNER GROCERY,125.00

2026-03-02,TARGET,not-a-number
";
    let mut config = amount_col_config();
    config.skip_rows = 2;
    let err = parse_csv_with_config(csv, &config).unwrap_err();
    let msg = err.to_string();
    assert!(msg.contains("row 5"), "expected the record number, got: {msg}");
}

#[test]
fn generic_description_column_concatenated_with_payee() {
    let csv = "\
Transaction Date,Description,Memo,Amount
2026-03-01,GROCERMART,Cardmember purchase,125.50
";
    let mut config = amount_col_config();
    config.description_column = Some("Memo".to_string());
    let records = parse_csv_with_config(csv, &config).unwrap();
    assert_eq!(records[0].payee, "GROCERMART — Cardmember purchase");
}

#[test]
fn generic_custom_date_format() {
    let csv = "\
Transaction Date,Description,Amount
03/15/2026,GROCERMART,125.50
";
    let mut config = amount_col_config();
    config.date_format = "%m/%d/%Y".to_string();
    let records = parse_csv_with_config(csv, &config).unwrap();
    assert_eq!(records[0].date, d(2026, 3, 15));
}

#[test]
fn generic_validation_rejects_both_amount_and_debit_columns() {
    let mut config = amount_col_config();
    config.amount_column = Some("Amount".to_string());
    config.debit_column  = Some("Debit".to_string());
    config.credit_column = Some("Credit".to_string());
    let err = config.validate().unwrap_err().to_string();
    assert!(err.contains("EITHER amount_column OR"),
            "wrong error: {err}");
}

#[test]
fn generic_validation_rejects_neither_amount_nor_debit_credit() {
    let mut config = amount_col_config();
    config.amount_column = None;
    config.debit_column  = None;
    config.credit_column = None;
    let err = config.validate().unwrap_err().to_string();
    assert!(err.contains("must set amount_column OR"),
            "wrong error: {err}");
}

/// Half-configured cases: debit set without credit (or vice versa). The
/// previous `!(has_debit && has_credit)` guard silently accepted these
/// because it required BOTH to be set to fail. The corrected
/// `(!has_debit || !has_credit)` rejects the asymmetric setup before
/// it can produce parser configs that would never extract a transaction.
#[test]
fn generic_validation_rejects_debit_only_without_credit() {
    let mut config = amount_col_config();
    config.amount_column = None;
    config.debit_column  = Some("Debit".to_string());
    config.credit_column = None;
    let err = config.validate().unwrap_err().to_string();
    assert!(err.contains("must set amount_column OR both debit_column and credit_column"),
            "asymmetric debit-only config must be rejected; got: {err}");
}

#[test]
fn generic_validation_rejects_credit_only_without_debit() {
    let mut config = amount_col_config();
    config.amount_column = None;
    config.debit_column  = None;
    config.credit_column = Some("Credit".to_string());
    let err = config.validate().unwrap_err().to_string();
    assert!(err.contains("must set amount_column OR both debit_column and credit_column"),
            "asymmetric credit-only config must be rejected; got: {err}");
}

#[test]
fn generic_validation_rejects_invalid_sign_convention() {
    let mut config = amount_col_config();
    config.sign_convention = "magical_thinking".to_string();
    let err = config.validate().unwrap_err().to_string();
    assert!(err.contains("sign_convention"), "wrong error: {err}");
}

#[test]
fn generic_validation_rejects_empty_date_format() {
    let mut config = amount_col_config();
    config.date_format = "".to_string();
    let err = config.validate().unwrap_err().to_string();
    assert!(err.contains("date_format"), "wrong error: {err}");
}

#[test]
fn generic_validation_rejects_uppercase_slug() {
    let mut config = amount_col_config();
    config.slug = "My-CU".to_string();
    let err = config.validate().unwrap_err().to_string();
    assert!(err.contains("kebab-case"), "wrong error: {err}");
}

#[test]
fn generic_validation_rejects_empty_slug() {
    let mut config = amount_col_config();
    config.slug = "".to_string();
    let err = config.validate().unwrap_err().to_string();
    assert!(err.contains("slug"), "wrong error: {err}");
}

#[test]
fn generic_errors_on_missing_required_column() {
    let csv = "\
Date,Notes,Amount
2026-03-01,GROCERMART,125.50
";
    let config = amount_col_config();  // expects "Transaction Date", not "Date"
    let err = parse_csv_with_config(csv, &config).unwrap_err().to_string();
    assert!(err.contains("Transaction Date"), "wrong error: {err}");
}

#[test]
fn generic_errors_on_invalid_date() {
    let csv = "\
Transaction Date,Description,Amount
not-a-date,GROCERMART,125.50
";
    let config = amount_col_config();
    let err = parse_csv_with_config(csv, &config).unwrap_err().to_string();
    assert!(err.to_lowercase().contains("date"), "wrong error: {err}");
}

// ── Detector tests ────────────────────────────────────────────────────────────

#[test]
fn detects_custom_parser_by_headers() {
    use glean_core::importer::detector::detect_custom_institution;
    let mut config = amount_col_config();
    config.header_contains = vec!["Transaction Date".into(), "Posted Amount".into()];
    let headers = vec![
        "Transaction Date".to_string(),
        "Description".to_string(),
        "Posted Amount".to_string(),
    ];
    let slug = detect_custom_institution(&headers, &[config]);
    assert_eq!(slug.as_deref(), Some("my-cu"));
}

#[test]
fn detects_custom_parser_by_filename_pattern() {
    use glean_core::importer::detector::detect_custom_by_filename;
    use std::path::Path;
    let mut config = amount_col_config();
    config.filename_pattern = Some("my-cu-*.csv".to_string());
    let slug = detect_custom_by_filename(Path::new("/tmp/my-cu-2026-03.csv"), &[config]);
    assert_eq!(slug.as_deref(), Some("my-cu"));
}

#[test]
fn filename_pattern_does_not_match_unrelated_file() {
    use glean_core::importer::detector::detect_custom_by_filename;
    use std::path::Path;
    let mut config = amount_col_config();
    config.filename_pattern = Some("my-cu-*.csv".to_string());
    let slug = detect_custom_by_filename(Path::new("/tmp/chase_checking.csv"), &[config]);
    assert_eq!(slug, None);
}

#[test]
fn header_detection_requires_all_tokens() {
    use glean_core::importer::detector::detect_custom_institution;
    let mut config = amount_col_config();
    config.header_contains = vec!["Transaction Date".into(), "Posted Amount".into()];
    let headers = vec![
        "Transaction Date".to_string(),
        "Description".to_string(),
    ];
    // "Posted Amount" is missing
    let slug = detect_custom_institution(&headers, &[config]);
    assert_eq!(slug, None);
}

// ── End-to-end integration through GleanStore ────────────────────────────────

const MINIMAL_TOML_WITH_CUSTOM: &str = r#"
[tithing]
base_accounts = ["income:salary"]
exclude_accounts = []
rate = 0.10

[sync]
journal_dir = "."
cache_path = ":memory:"

[[import.custom_parser]]
slug              = "my-cu"
display_name      = "My Credit Union"
header_contains   = ["Transaction Date", "Posted Amount"]
account           = "assets:checking:mycu"
date_column       = "Transaction Date"
date_format       = "%Y-%m-%d"
amount_column     = "Posted Amount"
payee_column      = "Description"
sign_convention   = "bank_positive_inflow"
"#;

const MYCU_CSV: &str = "\
Transaction Date,Description,Posted Amount
2026-03-01,GROCERMART,-125.50
2026-03-02,PAYROLL,5000.00
";

#[test]
fn store_import_preview_uses_custom_parser_when_matching_headers() {
    use glean_core::store::GleanStore;
    use tempfile::tempdir;
    let dir = tempdir().unwrap();
    std::fs::write(dir.path().join("glean.toml"), MINIMAL_TOML_WITH_CUSTOM).unwrap();
    std::fs::write(dir.path().join("unknown-export.csv"), MYCU_CSV).unwrap();

    let store = GleanStore::from_dir(dir.path()).unwrap();
    let preview = store.import_preview(&dir.path().join("unknown-export.csv")).unwrap();
    assert_eq!(preview.custom_parser_slug.as_deref(), Some("my-cu"));
    assert_eq!(preview.new_transactions.len(), 2);
    // Account from custom config should be present in at least one posting
    let all_accts: Vec<String> = preview.new_transactions.iter()
        .flat_map(|t| t.postings.iter().map(|p| p.account.clone()))
        .collect();
    assert!(all_accts.iter().any(|a| a == "assets:checking:mycu"),
            "custom account missing: {:?}", all_accts);
}

#[test]
fn store_save_custom_parser_upserts_glean_toml() {
    use glean_core::models::config::CustomParserConfig;
    use glean_core::store::GleanStore;
    use tempfile::tempdir;
    let dir = tempdir().unwrap();
    std::fs::write(dir.path().join("glean.toml"), MINIMAL_TOML_WITH_CUSTOM).unwrap();

    let mut store = GleanStore::from_dir(dir.path()).unwrap();
    // Update the existing "my-cu" parser: rename display_name
    let updated = CustomParserConfig {
        slug:              "my-cu".into(),
        display_name:      "My CU (renamed)".into(),
        filename_pattern:  None,
        header_contains:   vec!["Transaction Date".into(), "Posted Amount".into()],
        account:           "assets:checking:mycu:joint".into(),
        date_column:       "Transaction Date".into(),
        date_format:       "%Y-%m-%d".into(),
        amount_column:     Some("Posted Amount".into()),
        debit_column:      None,
        credit_column:     None,
        payee_column:      "Description".into(),
        description_column: None,
        sign_convention:   "bank_positive_inflow".into(),
        currency:          None,
        skip_rows:         0,
    };
    store.save_custom_parser(updated).unwrap();

    // Fresh read to confirm disk state
    let text = std::fs::read_to_string(dir.path().join("glean.toml")).unwrap();
    assert!(text.contains("My CU (renamed)"));
    assert!(text.contains("assets:checking:mycu:joint"));
    // Original display_name should be gone (upsert by slug)
    assert!(!text.contains(r#"display_name = "My Credit Union""#),
            "old display_name should have been replaced:\n{text}");
}

#[test]
fn store_save_custom_parser_rejects_invalid_config() {
    use glean_core::models::config::CustomParserConfig;
    use glean_core::store::GleanStore;
    use tempfile::tempdir;
    let dir = tempdir().unwrap();
    std::fs::write(dir.path().join("glean.toml"), MINIMAL_TOML_WITH_CUSTOM).unwrap();

    let mut store = GleanStore::from_dir(dir.path()).unwrap();
    let bad = CustomParserConfig {
        slug:              "BAD SLUG".into(),  // uppercase + space — invalid
        display_name:      "Bad".into(),
        account:           "assets:checking:bad".into(),
        date_column:       "Date".into(),
        date_format:       "%Y-%m-%d".into(),
        amount_column:     Some("Amount".into()),
        payee_column:      "Description".into(),
        sign_convention:   "bank_positive_outflow".into(),
        ..Default::default()
    };
    let err = store.save_custom_parser(bad).unwrap_err();
    match err {
        glean_core::error::GleanError::ConfigError(_) => {} // expected
        other => panic!("expected ConfigError, got {other:?}"),
    }
}

#[test]
fn store_preview_csv_columns_returns_structural_info() {
    use glean_core::store::GleanStore;
    use tempfile::tempdir;
    let dir = tempdir().unwrap();
    std::fs::write(dir.path().join("glean.toml"), MINIMAL_TOML_WITH_CUSTOM).unwrap();
    std::fs::write(dir.path().join("x.csv"), MYCU_CSV).unwrap();

    let store = GleanStore::from_dir(dir.path()).unwrap();
    let preview = store.preview_csv_columns(&dir.path().join("x.csv")).unwrap();
    assert_eq!(preview.headers, vec![
        "Transaction Date".to_string(),
        "Description".to_string(),
        "Posted Amount".to_string(),
    ]);
    assert_eq!(preview.sample_rows.len(), 2);
    assert_eq!(preview.total_rows, 2);
    assert_eq!(preview.suggested_date_column.as_deref(), Some("Transaction Date"));
    assert_eq!(preview.suggested_amount_column.as_deref(), Some("Posted Amount"));
    assert_eq!(preview.suggested_payee_column.as_deref(), Some("Description"));
    assert_eq!(preview.detected_custom_slug.as_deref(), Some("my-cu"));
}

#[test]
fn store_import_preview_with_custom_slug_parses_file() {
    use glean_core::store::GleanStore;
    use tempfile::tempdir;
    let dir = tempdir().unwrap();
    std::fs::write(dir.path().join("glean.toml"), MINIMAL_TOML_WITH_CUSTOM).unwrap();
    // Use a filename that does NOT trigger header auto-detection —
    // we want to confirm that passing `slug` explicitly still works.
    std::fs::write(dir.path().join("custom.csv"), MYCU_CSV).unwrap();

    let store = GleanStore::from_dir(dir.path()).unwrap();
    let preview = store.import_preview_with_custom(&dir.path().join("custom.csv"), "my-cu").unwrap();
    assert_eq!(preview.custom_parser_slug.as_deref(), Some("my-cu"));
    assert_eq!(preview.new_transactions.len(), 2);
}

#[test]
fn store_import_preview_with_unknown_slug_errors() {
    use glean_core::store::GleanStore;
    use tempfile::tempdir;
    let dir = tempdir().unwrap();
    std::fs::write(dir.path().join("glean.toml"), MINIMAL_TOML_WITH_CUSTOM).unwrap();
    std::fs::write(dir.path().join("x.csv"), MYCU_CSV).unwrap();

    let store = GleanStore::from_dir(dir.path()).unwrap();
    let err = store.import_preview_with_custom(&dir.path().join("x.csv"), "nope").unwrap_err();
    match err {
        glean_core::error::GleanError::ConfigError(msg) =>
            assert!(msg.contains("No custom parser"), "wrong msg: {msg}"),
        other => panic!("expected ConfigError, got {other:?}"),
    }
}
