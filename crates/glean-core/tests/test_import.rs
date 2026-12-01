use glean_core::models::config::GleanConfig;
use glean_core::importer::Institution;
use glean_core::importer::detector::detect_institution;
use glean_core::importer::builder::build_transaction;
use glean_core::importer::record::ImportRecord;
use glean_core::models::config::ImportConfig;
use glean_core::store::GleanStore;
use glean_core::importer::parsers::{
    CsvParser, PdfParser,
    chase_checking::ChaseCheckingParser,
    chase_sapphire::ChaseSapphireParser,
    amex::AmexParser,
    discover::DiscoverParser,
    capital_one::CapitalOneParser,
    venmo::VenmoParser,
    fidelity::FidelityParser,
    privacy::PrivacyParser,
    citi::CitiParser,
    square::SquareParser,
    zelle::ZelleParser,
    ally::AllyParser,
    wealthfront::WealthfrontParser,
    sofi::SofiParser,
    capital_one_pdf::CapitalOnePdfParser,
    fidelity_pdf::FidelityPdfParser,
};
use glean_core::importer::writer::{write_transactions, journal_path_for};
use glean_core::parser::journal::parse_journal_file;
use tempfile::tempdir;
use std::{fs, path::Path};
use rust_decimal_macros::dec;
use chrono::NaiveDate;

fn d(y: i32, m: u32, day: u32) -> NaiveDate { NaiveDate::from_ymd_opt(y, m, day).unwrap() }

/// The account an institution's rows book to under the default config — the leg
/// `find_duplicates` compares (report `B:B-03`).
fn inst_acct(institution: Institution) -> String {
    glean_core::importer::builder::institution_account(&institution, &ImportConfig::default())
}

/// The statement destination of a preview that has rows to import. `None` only
/// when there is nothing to write (report `B:B-22`).
fn stmt_dest(preview: &glean_core::importer::ImportPreview) -> std::path::PathBuf {
    preview.statement_dest.clone().expect("a preview with rows names its statement copy")
}

#[test]
fn chase_checking_parses_three_rows() {
    let path = Path::new("tests/sample/import/chase_checking.csv");
    let records = ChaseCheckingParser.parse(path).unwrap();
    assert_eq!(records.len(), 3);
}

#[test]
fn chase_checking_credit_becomes_negative_amount() {
    // SAMPLE EMPLOYER PAYROLL: CSV +3900.00 → ImportRecord -3900.00 (inflow)
    let path = Path::new("tests/sample/import/chase_checking.csv");
    let records = ChaseCheckingParser.parse(path).unwrap();
    let payroll = records.iter().find(|r| r.payee.contains("PAYROLL")).unwrap();
    assert_eq!(payroll.amount, dec!(-3900.00));
    assert_eq!(payroll.date, d(2026, 3, 23));
}

#[test]
fn chase_checking_debit_becomes_positive_amount() {
    // CORNER GROCERY: CSV -85.00 → ImportRecord +85.00 (outflow)
    let path = Path::new("tests/sample/import/chase_checking.csv");
    let records = ChaseCheckingParser.parse(path).unwrap();
    let grocermart = records.iter().find(|r| r.payee.contains("CORNER GROCERY")).unwrap();
    assert_eq!(grocermart.amount, dec!(85.00));
    assert_eq!(grocermart.date, d(2026, 3, 25));
}

/// The sample data's import config: maps the statement formats onto the
/// sample accounts in `tests/sample/simple.journal`.
fn sample_import_config() -> ImportConfig {
    glean_core::parser::config::parse_config_file(Path::new("tests/sample/glean.toml")).unwrap().import
}

/// [`inst_acct`] under the sample glean.toml's `[import.accounts]`, for tests
/// whose store is built from the sample journal.
fn sample_inst_acct(institution: Institution) -> String {
    glean_core::importer::builder::institution_account(&institution, &sample_import_config())
}

fn headers(s: &str) -> Vec<String> {
    s.split(',').map(|h| h.trim().to_string()).collect()
}

#[test]
fn detects_chase_checking_by_headers() {
    let h = headers("Details,Posting Date,Description,Amount,Type,Balance,Check or Slip #");
    assert_eq!(detect_institution(Path::new("statement.csv"), &h), Institution::ChaseChecking);
}

#[test]
fn detects_chase_sapphire_by_headers() {
    let h = headers("Transaction Date,Post Date,Description,Category,Type,Amount,Memo");
    assert_eq!(detect_institution(Path::new("statement.csv"), &h), Institution::ChaseSapphire);
}

#[test]
fn detects_amex_by_headers() {
    let h = headers("Date,Description,Card Member,Account #,Amount");
    assert_eq!(detect_institution(Path::new("statement.csv"), &h), Institution::Amex);
}

#[test]
fn detects_discover_by_headers() {
    let h = headers("Trans. Date,Post Date,Description,Amount,Category");
    assert_eq!(detect_institution(Path::new("statement.csv"), &h), Institution::Discover);
}

#[test]
fn detects_capital_one_by_headers() {
    let h = headers("Transaction Date,Posted Date,Card No.,Description,Category,Debit,Credit");
    assert_eq!(detect_institution(Path::new("statement.csv"), &h), Institution::CapitalOne);
}

#[test]
fn detects_venmo_by_headers() {
    let h = headers("Username,ID,Datetime,Type,Status,Note,From,To,Amount (total),Amount (tip),Amount (tax),Amount (fee),Funding Source,Destination,Beginning Balance,Ending Balance,Statement Period Venmo Fees,Terminal Location,Year to Date Venmo Fees,Disclaimer");
    assert_eq!(detect_institution(Path::new("statement.csv"), &h), Institution::Venmo);
}

#[test]
fn returns_unknown_for_unrecognized_headers() {
    let h = headers("Date,Reference,Description,Amount");
    assert_eq!(detect_institution(Path::new("statement.csv"), &h), Institution::Unknown);
}

#[test]
fn import_config_defaults_to_empty_when_absent() {
    let toml_str = r#"
[tithing]
base_accounts = ["income:salary"]
exclude_accounts = []
rate = 0.10
[sync]
journal_dir = "."
cache_path  = ":memory:"
"#;
    let config: GleanConfig = toml::from_str(toml_str).unwrap();
    assert!(config.import.accounts.is_empty());
    assert!(config.import.statements_dir.is_none());
}

#[test]
fn import_config_loads_account_overrides() {
    let toml_str = r#"
[tithing]
base_accounts = ["income:salary"]
exclude_accounts = []
rate = 0.10
[sync]
journal_dir = "."
cache_path  = ":memory:"
[import.accounts]
"chase-checking" = "assets:checking:chase:joint"
"chase-sapphire" = "liabilities:credit:sapphire:joint"
"#;
    let config: GleanConfig = toml::from_str(toml_str).unwrap();
    assert_eq!(config.import.accounts.get("chase-checking").unwrap(), "assets:checking:chase:joint");
}

// Chase Sapphire
#[test]
fn chase_sapphire_parses_three_rows() {
    let records = ChaseSapphireParser.parse(Path::new("tests/sample/import/chase_sapphire.csv")).unwrap();
    assert_eq!(records.len(), 3);
}

#[test]
fn chase_sapphire_charge_is_positive() {
    let records = ChaseSapphireParser.parse(Path::new("tests/sample/import/chase_sapphire.csv")).unwrap();
    let grocermart = records.iter().find(|r| r.payee.contains("CORNER GROCERY")).unwrap();
    assert_eq!(grocermart.amount, dec!(150.00));
    assert_eq!(grocermart.date, d(2026, 3, 6));
}

#[test]
fn chase_sapphire_payment_is_negative() {
    let records = ChaseSapphireParser.parse(Path::new("tests/sample/import/chase_sapphire.csv")).unwrap();
    let payment = records.iter().find(|r| r.payee.contains("PAYMENT")).unwrap();
    assert_eq!(payment.amount, dec!(-600.00));
}

// Amex
#[test]
fn amex_parses_three_rows() {
    let records = AmexParser.parse(Path::new("tests/sample/import/amex.csv")).unwrap();
    assert_eq!(records.len(), 3);
}

#[test]
fn amex_charge_is_positive() {
    let records = AmexParser.parse(Path::new("tests/sample/import/amex.csv")).unwrap();
    let wf = records.iter().find(|r| r.payee.contains("GREEN MARKET")).unwrap();
    assert_eq!(wf.amount, dec!(55.00));
    assert_eq!(wf.date, d(2026, 3, 12));
}

#[test]
fn amex_payment_is_negative() {
    let records = AmexParser.parse(Path::new("tests/sample/import/amex.csv")).unwrap();
    let payment = records.iter().find(|r| r.payee.contains("AUTOPAY")).unwrap();
    assert_eq!(payment.amount, dec!(-400.00));
}

// Discover
#[test]
fn discover_parses_three_rows() {
    let records = DiscoverParser.parse(Path::new("tests/sample/import/discover.csv")).unwrap();
    assert_eq!(records.len(), 3);
}

#[test]
fn discover_charge_is_positive() {
    let records = DiscoverParser.parse(Path::new("tests/sample/import/discover.csv")).unwrap();
    let streamco = records.iter().find(|r| r.payee.contains("STREAMCO")).unwrap();
    assert_eq!(streamco.amount, dec!(10.00));
    assert_eq!(streamco.date, d(2026, 3, 15));
}

#[test]
fn discover_payment_is_negative() {
    let records = DiscoverParser.parse(Path::new("tests/sample/import/discover.csv")).unwrap();
    let payment = records.iter().find(|r| r.payee.contains("PAYMENT")).unwrap();
    assert_eq!(payment.amount, dec!(-150.00));
}

// Capital One
#[test]
fn capital_one_parses_three_rows() {
    let records = CapitalOneParser.parse(Path::new("tests/sample/import/capital_one.csv")).unwrap();
    assert_eq!(records.len(), 3);
}

#[test]
fn capital_one_debit_is_positive() {
    let records = CapitalOneParser.parse(Path::new("tests/sample/import/capital_one.csv")).unwrap();
    let gadget_barn = records.iter().find(|r| r.payee.contains("GADGET BARN")).unwrap();
    assert_eq!(gadget_barn.amount, dec!(210.00));
    assert_eq!(gadget_barn.date, d(2026, 3, 5));
}

#[test]
fn capital_one_credit_is_negative() {
    let records = CapitalOneParser.parse(Path::new("tests/sample/import/capital_one.csv")).unwrap();
    let payment = records.iter().find(|r| r.payee.contains("PAYMENT")).unwrap();
    assert_eq!(payment.amount, dec!(-300.00));
}

#[test]
fn b_20_blank_lines_do_not_shift_the_import_line() {
    // B-20: the tag written into the journal is called glean-import-*line*,
    // and it counted CSV *records* — both csv-core and encoding/csv skip blank
    // lines, so after any blank line the provenance trail from a journal entry
    // back to its statement row pointed at the wrong row.
    let records = ChaseCheckingParser
        .parse(Path::new("tests/sample/import/chase_checking_blank_lines.csv"))
        .unwrap();
    assert_eq!(records.len(), 2);
    assert_eq!(records[1].payee, "ROW ON PHYSICAL LINE 5");
    assert_eq!(records[1].raw_row, 3, "it is still the 3rd record of the file");
    assert_eq!(records[1].source_line, 5, "but it sits on physical line 5");

    let tx = build_transaction(
        &records[1],
        &Institution::ChaseChecking,
        &ImportConfig::default(),
        "chase_checking_blank_lines.csv",
    );
    assert_eq!(
        tx.import_line,
        Some(5),
        "glean-import-line must be the physical line the row sits on"
    );
}

// B-17: six parsers predated csv_common and called Decimal::from_str directly,
// so the same "$75.50" cell imported from a Citi file and failed from an Amex
// one — same tool, same cell, opposite outcome, decided by which bank sent the
// file. All six now go through parse_csv_amount.
#[test]
fn b_17_amex_accepts_a_dollar_prefixed_amount() {
    let records = AmexParser
        .parse(Path::new("tests/sample/import/amex_dollar.csv"))
        .unwrap();
    assert_eq!(records[0].amount, dec!(75.50));
}

#[test]
fn b_17_capital_one_accepts_a_dollar_prefixed_amount() {
    let records = CapitalOneParser
        .parse(Path::new("tests/sample/import/capital_one_dollar.csv"))
        .unwrap();
    assert_eq!(records[0].amount, dec!(299.99)); // made-up amount
}

#[test]
fn b_17_chase_checking_accepts_a_dollar_prefixed_amount() {
    let records = ChaseCheckingParser
        .parse(Path::new("tests/sample/import/chase_checking_dollar.csv"))
        .unwrap();
    assert_eq!(records[0].amount, dec!(127.43)); // made-up amount
}

#[test]
fn b_17_chase_sapphire_accepts_a_dollar_prefixed_amount() {
    let records = ChaseSapphireParser
        .parse(Path::new("tests/sample/import/chase_sapphire_dollar.csv"))
        .unwrap();
    assert_eq!(records[0].amount, dec!(127.43)); // made-up amount
}

#[test]
fn b_17_discover_accepts_a_dollar_prefixed_amount() {
    let records = DiscoverParser
        .parse(Path::new("tests/sample/import/discover_dollar.csv"))
        .unwrap();
    assert_eq!(records[0].amount, dec!(89.99)); // made-up amount
}

#[test]
fn b_17_venmo_rejects_what_the_shared_cleaner_rejects() {
    // The inconsistency ran both ways: the six also accepted cells the other
    // eight reject. Venmo keeps its sign handling and hands the magnitude to
    // the shared cleaner, so "5,0,0" is no longer read as five hundred.
    let err = VenmoParser
        .parse(Path::new("tests/sample/import/venmo_comma_soup.csv"))
        .unwrap_err();
    let msg = err.to_string();
    assert!(
        msg.contains("row 2") && msg.contains("invalid amount"),
        "expected an invalid-amount error, got: {msg}"
    );
}

#[test]
fn b_17_venmo_invalid_amount_message_has_one_space_after_the_colon() {
    // The cell is "- $5,0,0.00". Venmo strips the sign and hands the
    // *magnitude* to the shared cleaner, so the magnitude is what the message
    // quotes — but the remainder still carried Venmo's space, and the message
    // came out as "invalid amount:  $5,0,0.00" with two spaces after the
    // colon. An error string that a second implementation cannot reproduce
    // character-for-character is a string neither of them can be tested
    // against, so this pins the whole thing.
    let err = VenmoParser
        .parse(Path::new("tests/sample/import/venmo_comma_soup.csv"))
        .unwrap_err();
    assert_eq!(
        err.to_string(),
        "CSV parse error: row 2: invalid amount: $5,0,0.00"
    );
}

#[test]
fn b_16_privacy_skips_non_settled_rows_instead_of_aborting() {
    // B-16: one AUTHORIZATION, DECLINE or VOID row — all routine in a
    // Privacy.com export — used to abort the whole parse, taking every settled
    // row with it. The user simply could not import their card statement.
    let (records, skipped) = PrivacyParser
        .parse_counted(Path::new("tests/sample/import/privacy_non_settled.csv"))
        .unwrap();
    assert_eq!(records.len(), 2, "both SALE rows must survive");
    assert_eq!(skipped, 3, "AUTHORIZATION, DECLINE and VOID are skipped, and counted");
}

#[test]
fn b_16_privacy_unknown_type_is_still_an_error() {
    // B-16 skips the three known non-settled types and nothing else: a type
    // glean has never seen is still the one error case.
    let err = PrivacyParser
        .parse(Path::new("tests/sample/import/privacy_unknown_type.csv"))
        .unwrap_err();
    let msg = err.to_string();
    assert!(
        msg.contains("row 3") && msg.contains("unknown transaction type: RETURN"),
        "expected an unknown-type error, got: {msg}"
    );
}

#[test]
fn b_11_capital_one_row_with_both_columns_errors() {
    // B-11: a row carrying both Debit and Credit — how some exporters render a
    // partially refunded charge — dropped the Credit and wrote a journal that
    // was $50 wrong *and balanced*, so nothing downstream could detect it.
    let err = CapitalOneParser
        .parse(Path::new("tests/sample/import/capital_one_both_columns.csv"))
        .unwrap_err();
    let msg = err.to_string();
    assert!(
        msg.contains("row 2") && msg.contains("both Debit and Credit are populated"),
        "expected an ambiguous-row error, got: {msg}"
    );
}

#[test]
fn b_11_citi_row_with_both_columns_errors() {
    // B-11: same shape in the Citi parser.
    let err = CitiParser
        .parse(Path::new("tests/sample/import/citi_both_columns.csv"))
        .unwrap_err();
    let msg = err.to_string();
    assert!(
        msg.contains("row 2") && msg.contains("both Debit and Credit are populated"),
        "expected an ambiguous-row error, got: {msg}"
    );
}

// Venmo
#[test]
fn venmo_parses_two_rows() {
    let records = VenmoParser.parse(Path::new("tests/sample/import/venmo.csv")).unwrap();
    assert_eq!(records.len(), 2);
}

#[test]
fn venmo_multibyte_datetime_errors_instead_of_panicking() {
    // The Datetime cell is "€€€€2026" — byte 10 falls inside the 4th € (a
    // 3-byte codepoint), so slicing &datetime_str[..10] would panic.
    let res = VenmoParser.parse(Path::new(
        "tests/sample/import/venmo_multibyte_date.csv",
    ));
    assert!(
        res.is_err(),
        "a multibyte codepoint at byte 10 of the datetime must return Err, not panic"
    );
}

#[test]
fn venmo_sent_payment_is_positive() {
    // "- $20.00" = money sent = outflow
    let records = VenmoParser.parse(Path::new("tests/sample/import/venmo.csv")).unwrap();
    // Found by its note: the payee is the counterparty, the Note is in notes.
    let lunch = records.iter().find(|r| r.notes.as_deref().is_some_and(|n| n.starts_with("Lunch split"))).unwrap();
    assert_eq!(lunch.amount, dec!(20.00));
    assert_eq!(lunch.date, d(2026, 3, 8));
}

#[test]
fn venmo_received_payment_is_negative() {
    // "+ $120.00" = money received = inflow
    let records = VenmoParser.parse(Path::new("tests/sample/import/venmo.csv")).unwrap();
    let groceries = records.iter().find(|r| r.notes.as_deref().is_some_and(|n| n.starts_with("Shared groceries"))).unwrap();
    assert_eq!(groceries.amount, dec!(-120.00));
}

#[test]
fn b_04_venmo_unspaced_minus_is_outflow() {
    // B-04: "- $25.00" and "-25.00" are the same payment. The minus carries the
    // meaning whether or not a space follows it; both must be outflow (positive).
    let records = VenmoParser
        .parse(Path::new("tests/sample/import/venmo_unspaced_sign.csv"))
        .unwrap();
    assert_eq!(records.len(), 1);
    assert_eq!(
        records[0].amount,
        dec!(25.00),
        "a bare -25.00 is money sent: ImportRecord positive = outflow"
    );
}

#[test]
fn b_04_venmo_unsigned_amount_errors() {
    // B-04: a Venmo amount with no direction sign is not a third convention —
    // it is unreadable, and guessing inverts the row.
    let err = VenmoParser
        .parse(Path::new("tests/sample/import/venmo_unsigned_amount.csv"))
        .unwrap_err();
    let msg = err.to_string();
    assert!(
        msg.contains("row 2") && msg.contains("no direction sign"),
        "expected an unsigned-amount error naming the row, got: {msg}"
    );
}

#[test]
fn b_04_venmo_double_negative_is_rejected_not_inverted() {
    // B-04: the guard strips *one* leading sign and hands the rest to the
    // shared cleaner, whose shape allows a sign of its own. So "- -25.00" read
    // as sent=true with a magnitude of -25.00, and the row landed as -25.00 —
    // money *in*. That is the exact silent inversion B-04's error arm exists
    // to prevent, reintroduced one layer down.
    let err = VenmoParser
        .parse(Path::new("tests/sample/import/venmo_double_minus.csv"))
        .unwrap_err();
    assert_eq!(
        err.to_string(),
        "CSV parse error: row 2: invalid amount: - -25.00"
    );
}

#[test]
fn b_04_venmo_double_plus_is_rejected_not_inverted() {
    // The same hole in the other direction: "+ +25.00" read as received with a
    // magnitude of +25.00, negated to -25.00. It happens to agree with the
    // sign here, but the cell is no more readable than its twin above and
    // guessing at it is what B-04 refuses to do.
    let err = VenmoParser
        .parse(Path::new("tests/sample/import/venmo_double_plus.csv"))
        .unwrap_err();
    assert_eq!(
        err.to_string(),
        "CSV parse error: row 2: invalid amount: + +25.00"
    );
}

fn make_record(amount: rust_decimal::Decimal) -> ImportRecord {
    ImportRecord {
        date: chrono::NaiveDate::from_ymd_opt(2026, 3, 15).unwrap(),
        payee: "SAMPLE WEBSHOP".to_string(),
        amount,
        raw_row: 2,
        source_line: 2,
        notes: None,
    }
}

#[test]
fn build_tx_outflow_creates_expense_and_institution_postings() {
    let record = make_record(dec!(50.00));  // outflow
    let tx = build_transaction(&record, &Institution::ChaseSapphire, &ImportConfig::default(), "test.csv");
    assert_eq!(tx.postings.len(), 2);
    let exp = tx.postings.iter().find(|p| p.account == "expenses:uncategorized").unwrap();
    assert_eq!(exp.amount, dec!(50.00));
    let inst = tx.postings.iter().find(|p| p.account.starts_with("liabilities:credit:chase")).unwrap();
    assert_eq!(inst.amount, dec!(-50.00));
}

#[test]
fn build_tx_inflow_creates_institution_and_income_postings() {
    let record = make_record(dec!(-5000.00));  // inflow
    let tx = build_transaction(&record, &Institution::ChaseChecking, &ImportConfig::default(), "test.csv");
    assert_eq!(tx.postings.len(), 2);
    let inst = tx.postings.iter().find(|p| p.account.starts_with("assets:checking")).unwrap();
    assert_eq!(inst.amount, dec!(5000.00));
    let inc = tx.postings.iter().find(|p| p.account == "income:uncategorized").unwrap();
    assert_eq!(inc.amount, dec!(-5000.00));
}

#[test]
fn build_tx_is_unreviewed_with_import_metadata() {
    let record = make_record(dec!(50.00));
    let tx = build_transaction(&record, &Institution::ChaseSapphire, &ImportConfig::default(), "test.csv");
    assert!(!tx.reviewed);
    assert_eq!(tx.import_source.as_deref(), Some("chase-sapphire-csv"));
    assert_eq!(tx.import_file.as_deref(), Some("test.csv"));
    assert_eq!(tx.import_line, Some(2));
    assert!(tx.auto_categorized);
}

#[test]
fn build_tx_uses_config_account_override() {
    let mut config = ImportConfig::default();
    config.accounts.insert("chase-sapphire".to_string(), "liabilities:credit:sapphire:joint".to_string());
    let record = make_record(dec!(50.00));
    let tx = build_transaction(&record, &Institution::ChaseSapphire, &config, "test.csv");
    let inst = tx.postings.iter().find(|p| p.account == "liabilities:credit:sapphire:joint");
    assert!(inst.is_some(), "should use config override account");
}

#[test]
fn duplicate_detected_for_existing_grocery_transaction() {
    // simple.journal has Corner Grocery $150.00 on 2026-03-06 on liabilities:credit:sample-card
    let store = GleanStore::from_dir(std::path::Path::new("tests/sample")).unwrap();
    // Build a candidate with the same date, amount, and account
    let record = ImportRecord {
        date:    chrono::NaiveDate::from_ymd_opt(2026, 3, 6).unwrap(),
        payee:   "CORNER GROCERY".to_string(),
        amount:  dec!(150.00),  // outflow
        raw_row: 2,
        source_line: 2,
        notes: None,
    };
    let tx = build_transaction(&record, &Institution::ChaseSapphire, &sample_import_config(), "test.csv");
    let dupes = store.find_import_duplicates(&[tx], &sample_inst_acct(Institution::ChaseSapphire)).unwrap();
    assert_eq!(dupes.len(), 1, "should detect existing Corner Grocery as duplicate");
}

#[test]
fn no_duplicate_for_different_amount() {
    let store = GleanStore::from_dir(std::path::Path::new("tests/sample")).unwrap();
    let record = ImportRecord {
        date:    chrono::NaiveDate::from_ymd_opt(2026, 3, 6).unwrap(),
        payee:   "CORNER GROCERY".to_string(),
        amount:  dec!(200.00),  // different amount
        raw_row: 2,
        source_line: 2,
        notes: None,
    };
    let tx = build_transaction(&record, &Institution::ChaseSapphire, &sample_import_config(), "test.csv");
    let dupes = store.find_import_duplicates(&[tx], &sample_inst_acct(Institution::ChaseSapphire)).unwrap();
    assert!(dupes.is_empty());
}

#[test]
fn no_false_duplicate_across_institutions() {
    // A Fidelity CMA import creates an `expenses:uncategorized $40.00` offset posting.
    // A subsequent Privacy.com import for the same merchant/amount should NOT be flagged
    // as a duplicate — they're different institutions funding the same purchase.
    let tmp = tempdir().unwrap();
    let data_dir = tmp.path().join("data");
    fs::create_dir_all(&data_dir).unwrap();
    fs::copy("tests/sample/glean.toml", data_dir.join("glean.toml")).unwrap();
    fs::copy("tests/sample/accounts.journal", data_dir.join("accounts.journal")).unwrap();

    // 1. Import a Fidelity transaction (the bank-side debit to Privacy.com)
    let fidelity_record = ImportRecord {
        date:    chrono::NaiveDate::from_ymd_opt(2026, 3, 15).unwrap(),
        payee:   "DIRECT DEBIT SAMPLE CARD SERVICE".to_string(),
        amount:  dec!(40.00),
        raw_row: 2,
        source_line: 2,
        notes: None,
    };
    let fidelity_tx = build_transaction(&fidelity_record, &Institution::Fidelity, &ImportConfig::default(), "fidelity.csv");
    let journal_path = data_dir.join("2026").join("03-march.journal");
    write_transactions(&[fidelity_tx], &journal_path).unwrap();

    // 2. Rebuild store to pick up the written transaction
    let store = GleanStore::from_dir(&data_dir).unwrap();

    // 3. Now check if a Privacy.com transaction for the same amount/date is a "duplicate"
    let privacy_record = ImportRecord {
        date:    chrono::NaiveDate::from_ymd_opt(2026, 3, 15).unwrap(),
        payee:   "SAMPLE WEBSHOP*ORDER1".to_string(),
        amount:  dec!(40.00),
        raw_row: 2,
        source_line: 2,
        notes: None,
    };
    let privacy_tx = build_transaction(&privacy_record, &Institution::Privacy, &ImportConfig::default(), "privacy.csv");
    let dupes = store.find_import_duplicates(&[privacy_tx], &inst_acct(Institution::Privacy)).unwrap();
    assert!(dupes.is_empty(),
        "Privacy.com transaction should NOT be flagged as duplicate of Fidelity transaction");
}

#[test]
fn no_duplicate_for_far_future_date() {
    let store = GleanStore::from_dir(std::path::Path::new("tests/sample")).unwrap();
    let record = ImportRecord {
        date:    chrono::NaiveDate::from_ymd_opt(2026, 6, 5).unwrap(),  // different month
        payee:   "CORNER GROCERY".to_string(),
        amount:  dec!(150.00),
        raw_row: 2,
        source_line: 2,
        notes: None,
    };
    let tx = build_transaction(&record, &Institution::ChaseSapphire, &sample_import_config(), "test.csv");
    let dupes = store.find_import_duplicates(&[tx], &sample_inst_acct(Institution::ChaseSapphire)).unwrap();
    assert!(dupes.is_empty());
}

#[test]
fn write_then_parse_roundtrip() {
    let tmp = tempdir().unwrap();
    let journal_path = tmp.path().join("2026").join("03-march.journal");

    let record = ImportRecord {
        date:    chrono::NaiveDate::from_ymd_opt(2026, 3, 15).unwrap(),
        payee:   "SAMPLE WEBSHOP".to_string(),
        amount:  dec!(50.00),
        raw_row: 2,
        source_line: 2,
        notes: None,
    };
    let tx = build_transaction(&record, &Institution::ChaseSapphire, &ImportConfig::default(), "test.csv");
    write_transactions(&[tx], &journal_path).unwrap();

    assert!(journal_path.exists(), "journal file should be created");
    let parsed = parse_journal_file(&journal_path, journal_path.parent().unwrap()).unwrap();
    assert_eq!(parsed.len(), 1);
    assert_eq!(parsed[0].payee, "SAMPLE WEBSHOP");
    assert!(!parsed[0].reviewed);
    assert_eq!(parsed[0].postings.len(), 2);

    let expense = parsed[0].postings.iter()
        .find(|p| p.account == "expenses:uncategorized").unwrap();
    assert_eq!(expense.amount, dec!(50.00));
}

#[test]
fn write_appends_to_existing_file() {
    let tmp = tempdir().unwrap();
    let journal_path = tmp.path().join("test.journal");

    let make_tx = |payee: &str| {
        let record = ImportRecord {
            date: chrono::NaiveDate::from_ymd_opt(2026, 3, 15).unwrap(),
            payee: payee.to_string(), amount: dec!(10.00), raw_row: 1, source_line: 1, notes: None
        };
        build_transaction(&record, &Institution::ChaseChecking, &ImportConfig::default(), "f.csv")
    };

    write_transactions(&[make_tx("TX1")], &journal_path).unwrap();
    write_transactions(&[make_tx("TX2")], &journal_path).unwrap();

    let parsed = parse_journal_file(&journal_path, journal_path.parent().unwrap()).unwrap();
    assert_eq!(parsed.len(), 2);
}

#[test]
fn journal_path_for_computes_correct_path() {
    let base = std::path::PathBuf::from("/data/journals");
    let path = journal_path_for(&base, 2026, 3);
    assert_eq!(path, std::path::PathBuf::from("/data/journals/2026/03-march.journal"));
}

// ── Pipeline integration tests ────────────────────────────────────────────────

fn setup_import_dir() -> (tempfile::TempDir, std::path::PathBuf) {
    let tmp = tempfile::tempdir().unwrap();
    let data_dir = tmp.path().join("data");
    fs::create_dir_all(&data_dir).unwrap();
    // Copy fixture files (journal + toml) into data_dir
    let fixture_dir = std::path::Path::new("tests/sample");
    for entry in walkdir::WalkDir::new(fixture_dir).min_depth(1).max_depth(1) {
        let entry = entry.unwrap();
        let name = entry.file_name().to_string_lossy();
        if name.ends_with(".journal") || name.ends_with(".toml") {
            fs::copy(entry.path(), data_dir.join(&*name)).unwrap();
        }
    }
    // Copy the chase_checking fixture CSV to a temp location outside data_dir
    let csv_dest = tmp.path().join("chase_checking.csv");
    fs::copy("tests/sample/import/chase_checking.csv", &csv_dest).unwrap();
    (tmp, csv_dest)
}

#[test]
fn import_preview_detects_chase_checking() {
    let (tmp, csv_path) = setup_import_dir();
    let data_dir = tmp.path().join("data");
    let store = GleanStore::from_dir(&data_dir).unwrap();

    let preview = store.import_preview(&csv_path).unwrap();
    assert_eq!(preview.institution, Institution::ChaseChecking);
    // All 3 CSV rows should be accounted for across new + duplicate buckets
    let total = preview.new_transactions.len() + preview.duplicates.len();
    assert_eq!(total, 3, "should have processed all 3 CSV rows");
}

#[test]
fn import_commit_writes_journal_file() {
    let (tmp, csv_path) = setup_import_dir();
    let data_dir = tmp.path().join("data");
    let mut store = GleanStore::from_dir(&data_dir).unwrap();

    let preview = store.import_preview(&csv_path).unwrap();
    assert!(!preview.new_transactions.is_empty(), "test fixture requires non-duplicate transactions to import");
    let result = store.import_commit(&preview).unwrap();
    assert_eq!(result.imported_count, preview.new_transactions.len());
    assert!(result.journal_paths[0].as_path().exists(), "journal file should be written to disk");
    assert!(result.statement_path.as_deref().unwrap().exists(), "statement file should be copied to disk");
}

#[test]
fn import_commit_applies_category_override() {
    use glean_core::importer::pipeline::PreviewOverride;
    let (tmp, csv_path) = setup_import_dir();
    let data_dir = tmp.path().join("data");
    let mut store = GleanStore::from_dir(&data_dir).unwrap();

    let preview = store.import_preview(&csv_path).unwrap();
    assert!(!preview.new_transactions.is_empty());
    // Pick the first transaction — find its auto-categorized expenses/income account
    let first = &preview.new_transactions[0];
    let has_outflow = first.postings.iter().any(|p|
        p.account == "expenses:uncategorized" || p.account.starts_with("expenses:"));

    // If this fixture row isn't an expense, just make the test resilient: pick any.
    let tx_id = first.id;

    let new_category = if has_outflow {
        "expenses:food:groceries"
    } else {
        "income:salary"
    };
    let overrides = vec![PreviewOverride {
        tx_id,
        category: Some(new_category.to_string()),
        tags: vec![],
    }];

    let result = store
        .import_commit_with_overrides(&preview, &overrides)
        .unwrap();
    assert_eq!(result.imported_count, preview.new_transactions.len());

    // Read the journal — new_category must appear
    let content = std::fs::read_to_string(result.journal_paths[0].as_path()).unwrap();
    assert!(
        content.contains(new_category),
        "journal must contain override category '{new_category}'; got:\n{content}"
    );
}

#[test]
fn import_commit_applies_tag_override() {
    use glean_core::importer::pipeline::PreviewOverride;
    let (tmp, csv_path) = setup_import_dir();
    let data_dir = tmp.path().join("data");
    let mut store = GleanStore::from_dir(&data_dir).unwrap();

    let preview = store.import_preview(&csv_path).unwrap();
    assert!(!preview.new_transactions.is_empty());
    let tx_id = preview.new_transactions[0].id;
    let overrides = vec![PreviewOverride {
        tx_id,
        category: None,
        tags: vec!["trip:sample-2026".to_string()],
    }];

    let result = store
        .import_commit_with_overrides(&preview, &overrides)
        .unwrap();
    let content = std::fs::read_to_string(result.journal_paths[0].as_path()).unwrap();
    assert!(
        content.contains("trip:sample-2026"),
        "journal must contain the override tag; got:\n{content}"
    );
    // Every posting on the target tx should carry the tag (2 postings)
    assert_eq!(content.matches("trip:sample-2026").count(), 2);
}

#[test]
fn import_commit_overrides_multiple_rows() {
    use glean_core::importer::pipeline::PreviewOverride;
    let (tmp, csv_path) = setup_import_dir();
    let data_dir = tmp.path().join("data");
    let mut store = GleanStore::from_dir(&data_dir).unwrap();

    let preview = store.import_preview(&csv_path).unwrap();
    assert!(preview.new_transactions.len() >= 2, "need >= 2 candidate tx");

    let overrides: Vec<PreviewOverride> = preview.new_transactions.iter()
        .take(2)
        .map(|tx| PreviewOverride {
            tx_id: tx.id,
            category: None,
            tags: vec!["trip:sample-2026".to_string()],
        })
        .collect();

    let result = store
        .import_commit_with_overrides(&preview, &overrides)
        .unwrap();
    let content = std::fs::read_to_string(result.journal_paths[0].as_path()).unwrap();
    // 2 transactions * 2 postings each = 4 tag occurrences minimum
    assert!(
        content.matches("trip:sample-2026").count() >= 4,
        "expected >= 4 tag occurrences (2 tx * 2 postings); got:\n{content}"
    );
}

#[test]
fn import_commit_without_overrides_behaves_unchanged() {
    use glean_core::importer::pipeline::PreviewOverride;
    let (tmp, csv_path) = setup_import_dir();
    let data_dir = tmp.path().join("data");
    let mut store = GleanStore::from_dir(&data_dir).unwrap();

    let preview = store.import_preview(&csv_path).unwrap();
    let no_overrides: Vec<PreviewOverride> = Vec::new();
    let result = store
        .import_commit_with_overrides(&preview, &no_overrides)
        .unwrap();
    assert_eq!(result.imported_count, preview.new_transactions.len());
    assert!(result.journal_paths[0].as_path().exists());
}

// ── `A:A-DB-2b` — the import override path had its own, laxer tag rule ───────
//
// `pipeline::validate_tag_str` was a copy of `store::validate_tag` minus that
// validator's last rule: no `;` and no `,`, hledger's comment and tag-list
// delimiters. So a tag the store rejects on every other surface — `trip,utah`
// — went from the GUI's import-preview screen straight into the journal, and
// `A:A-DB-2`'s `GROUP_CONCAT` read-back then split it into two tags on the way
// back out. One concept, two validators, and only one of them hardened.

/// The discriminating input: a *well-formed* `key:value` tag that happens to
/// carry a comma. `trip,utah` would not do — with no `:` at all, both
/// validators already reject it on the colon-count rule and the gap stays
/// hidden. Only a tag that passes every rule the pipeline had shows it.
const COMMA_TAG: &str = "trip:utah,north";

/// `ImportResult` is not `Debug`, so `expect_err` is unavailable — this is the
/// same thing spelled out.
fn commit_override_err(
    store: &mut GleanStore,
    preview: &glean_core::importer::pipeline::ImportPreview,
    overrides: &[glean_core::importer::pipeline::PreviewOverride],
) -> String {
    match store.import_commit_with_overrides(preview, overrides) {
        Ok(_) => panic!("expected the override tag to be rejected"),
        Err(e) => e.to_string(),
    }
}

#[test]
fn a_db_2b_override_tag_with_a_comma_is_rejected_before_any_write() {
    use glean_core::importer::pipeline::PreviewOverride;
    let (tmp, csv_path) = setup_import_dir();
    let data_dir = tmp.path().join("data");
    let mut store = GleanStore::from_dir(&data_dir).unwrap();

    let preview = store.import_preview(&csv_path).unwrap();
    assert!(!preview.new_transactions.is_empty());
    let overrides = vec![PreviewOverride {
        tx_id: preview.new_transactions[0].id,
        category: None,
        tags: vec![COMMA_TAG.to_string()],
    }];

    let err = commit_override_err(&mut store, &preview, &overrides);
    assert_eq!(
        err,
        "Validation error: Tag must not contain ';' or ',' (hledger delimiters): \"trip:utah,north\"",
    );
    assert!(
        !preview.journal_paths[0].as_path().exists(),
        "the rejection must beat the journal write, not follow it"
    );
}

#[test]
fn a_db_2b_override_tag_with_a_semicolon_is_rejected_too() {
    use glean_core::importer::pipeline::PreviewOverride;
    let (tmp, csv_path) = setup_import_dir();
    let data_dir = tmp.path().join("data");
    let mut store = GleanStore::from_dir(&data_dir).unwrap();

    let preview = store.import_preview(&csv_path).unwrap();
    let overrides = vec![PreviewOverride {
        tx_id: preview.new_transactions[0].id,
        category: None,
        tags: vec!["trip:utah;north".to_string()],
    }];
    assert!(
        store.import_commit_with_overrides(&preview, &overrides).is_err(),
        "a semicolon in an override tag must be rejected"
    );
}

/// The point of the fix is not "the pipeline also rejects commas" but "there is
/// one rule and one message". Pin them against each other so a future edit to
/// either one has to move both.
#[test]
fn a_db_2b_override_rejection_is_the_stores_own_message() {
    use glean_core::importer::pipeline::PreviewOverride;
    let (tmp, csv_path) = setup_import_dir();
    let data_dir = tmp.path().join("data");
    let mut store = GleanStore::from_dir(&data_dir).unwrap();

    // `add_tags` validates before it looks the transaction up, so any id will
    // do — the message is the store's, unchanged.
    let from_store = store
        .add_tags(uuid::Uuid::new_v4(), &[COMMA_TAG.to_string()])
        .expect_err("the store rejects this tag")
        .to_string();

    let preview = store.import_preview(&csv_path).unwrap();
    let overrides = vec![PreviewOverride {
        tx_id: preview.new_transactions[0].id,
        category: None,
        tags: vec![COMMA_TAG.to_string()],
    }];
    let from_pipeline = commit_override_err(&mut store, &preview, &overrides);

    assert_eq!(
        from_pipeline, from_store,
        "the import override path must reject a tag with the store's own message"
    );
}

// Fidelity
#[test]
fn fidelity_detects_institution() {
    let headers = vec![
        "Run Date".to_string(), "Action".to_string(), "Symbol".to_string(),
        "Security Description".to_string(), "Security Type".to_string(),
        "Quantity".to_string(), "Price ($)".to_string(), "Commission ($)".to_string(),
        "Amount ($)".to_string(), "Settlement Date".to_string(),
        "Account Name".to_string(), "Account Number".to_string(), "Transaction Number".to_string(),
    ];
    assert_eq!(
        detect_institution(std::path::Path::new("fidelity.csv"), &headers),
        glean_core::importer::Institution::Fidelity
    );
}

#[test]
fn fidelity_parses_three_cash_rows_skips_reinvestment() {
    let path = std::path::Path::new("tests/sample/import/fidelity.csv");
    let records = FidelityParser.parse(path).unwrap();
    assert_eq!(records.len(), 3, "expected 3 cash rows (REINVESTMENT with empty Amount skipped)");
}

#[test]
fn fidelity_contribution_is_inflow() {
    let path = std::path::Path::new("tests/sample/import/fidelity.csv");
    let records = FidelityParser.parse(path).unwrap();
    let contrib = records.iter().find(|r| r.payee.contains("CONTRIBUTION")).unwrap();
    assert!(contrib.amount < rust_decimal::Decimal::ZERO,
        "CONTRIBUTION should be inflow (negative), got {}", contrib.amount);
    assert_eq!(contrib.amount, dec!(-600.00));
    assert_eq!(contrib.date, d(2026, 3, 2));
}

#[test]
fn fidelity_buy_is_outflow() {
    let path = std::path::Path::new("tests/sample/import/fidelity.csv");
    let records = FidelityParser.parse(path).unwrap();
    let buy = records.iter().find(|r| r.payee.contains("YOU BOUGHT")).unwrap();
    assert!(buy.amount > rust_decimal::Decimal::ZERO,
        "YOU BOUGHT should be outflow (positive), got {}", buy.amount);
    assert_eq!(buy.amount, dec!(790.00));
    assert_eq!(buy.payee, "YOU BOUGHT SMPLX");
}

#[test]
fn fidelity_dividend_is_inflow() {
    let path = std::path::Path::new("tests/sample/import/fidelity.csv");
    let records = FidelityParser.parse(path).unwrap();
    let div = records.iter().find(|r| r.payee.contains("DIVIDEND")).unwrap();
    assert_eq!(div.amount, dec!(-5.00));
    assert_eq!(div.payee, "DIVIDEND RECEIVED SMPLX");
}

// Fidelity CMA (cash management) — different column layout than retirement
// exports, plus leading blank lines. Exercises header-based column lookup.
#[test]
fn fidelity_cma_parses_all_rows_despite_leading_blank_lines() {
    let path = std::path::Path::new("tests/sample/import/fidelity_cma.csv");
    let records = FidelityParser.parse(path).unwrap();
    assert_eq!(records.len(), 4, "expected 4 cash rows from CMA fixture");
}

#[test]
fn fidelity_cma_payroll_deposit_is_inflow() {
    let path = std::path::Path::new("tests/sample/import/fidelity_cma.csv");
    let records = FidelityParser.parse(path).unwrap();
    let payroll = records.iter().find(|r| r.payee.contains("PAYROLL")).unwrap();
    assert_eq!(payroll.amount, dec!(-1200.00),
        "CMA payroll deposit should be inflow (negative)");
    assert_eq!(payroll.date, d(2026, 3, 27));
}

#[test]
fn fidelity_cma_direct_debit_is_outflow() {
    let path = std::path::Path::new("tests/sample/import/fidelity_cma.csv");
    let records = FidelityParser.parse(path).unwrap();
    let debit = records.iter().find(|r| r.payee.contains("CARD SERVICES")).unwrap();
    assert_eq!(debit.amount, dec!(375.00),
        "CMA card payment should be outflow (positive)");
}

#[test]
fn fidelity_cma_dividend_is_inflow() {
    let path = std::path::Path::new("tests/sample/import/fidelity_cma.csv");
    let records = FidelityParser.parse(path).unwrap();
    let div = records.iter().find(|r| r.payee.contains("DIVIDEND")).unwrap();
    assert_eq!(div.amount, dec!(-40.00));
}

// Privacy.com
#[test]
fn privacy_detects_institution() {
    let headers = vec![
        "uuid".into(), "settlement-uuid".into(), "type".into(),
        "transaction-timestamp".into(), "amount-usd".into(),
        "descriptor".into(), "card-uuid".into(), "card-last-four".into(),
    ];
    assert_eq!(
        detect_institution(std::path::Path::new("privacy.csv"), &headers),
        Institution::Privacy
    );
}

#[test]
fn privacy_parses_four_rows() {
    let records = PrivacyParser.parse(Path::new("tests/sample/import/privacy.csv")).unwrap();
    assert_eq!(records.len(), 4);
}

#[test]
fn privacy_sale_is_outflow() {
    let records = PrivacyParser.parse(Path::new("tests/sample/import/privacy.csv")).unwrap();
    let webshop = records.iter().find(|r| r.payee.contains("WEBSHOP")).unwrap();
    assert_eq!(webshop.amount, dec!(65.00));
    assert_eq!(webshop.date, d(2026, 3, 15));
}

#[test]
fn privacy_refund_is_inflow() {
    let records = PrivacyParser.parse(Path::new("tests/sample/import/privacy.csv")).unwrap();
    let refund = records.iter().find(|r| r.payee.contains("WEBSHOP") && r.amount < dec!(0)).unwrap();
    assert_eq!(refund.amount, dec!(-65.00));
    assert_eq!(refund.date, d(2026, 3, 17));
}

#[test]
fn privacy_uses_descriptor_as_payee() {
    let records = PrivacyParser.parse(Path::new("tests/sample/import/privacy.csv")).unwrap();
    let tunebox = records.iter().find(|r| r.payee == "TUNEBOX MUSIC").unwrap();
    assert_eq!(tunebox.amount, dec!(15.00));
}

#[test]
fn privacy_reads_columns_by_header_not_index() {
    // Privacy.com inserted a `credits-applied` column between `amount-usd` and
    // `descriptor`. The parser addressed columns by fixed index, so descriptor
    // slid out from under index 5 and every row imported with the credit cell
    // as its payee — 312 real transactions landed in the ledger with the payee
    // "0.00", uncategorizable, because no rule can match a number. The amount
    // and date columns sat before the insertion point and stayed correct, which
    // is exactly why it was silent. Address columns by header name.
    let records = PrivacyParser
        .parse(Path::new("tests/sample/import/privacy_credits_applied.csv"))
        .unwrap();
    assert_eq!(records.len(), 3);
    assert_eq!(records[0].payee, "GRUBHUB*EXAMPLEPIZZA");
    assert_eq!(records[0].amount, dec!(3.40)); // made-up amount
    // REFUND is an inflow, and `credits-applied` is not the amount.
    assert_eq!(records[2].payee, "AMAZON MKTPL*EXAMPLE02");
    assert_eq!(records[2].amount, dec!(-18.27)); // made-up amount
}

#[test]
fn privacy_refund_with_negative_amount_is_still_an_inflow() {
    // The real export writes a REFUND's amount-usd already negative. Negating
    // it again turned every refund into a charge — which then matched the
    // bank's payout of the same refund and was skipped as a duplicate.
    let records = PrivacyParser
        .parse(Path::new("tests/sample/import/privacy_negative_refund.csv"))
        .unwrap();
    assert_eq!(records.len(), 2);
    assert_eq!(records[0].amount, dec!(22.15)); // made-up amount
    assert_eq!(records[1].amount, dec!(-22.15)); // made-up amount
}

#[test]
fn privacy_empty_timestamp_returns_error_not_panic() {
    // Regression: `&timestamp[..10]` used to panic when the timestamp cell was
    // shorter than 10 bytes. It must now return Err.
    use std::io::Write;
    let mut f = tempfile::NamedTempFile::new().unwrap();
    writeln!(f, "uuid,settlement-uuid,type,transaction-timestamp,amount-usd,descriptor,card-uuid,card-last-four").unwrap();
    writeln!(f, "u1,s1,SALE,,40.00,TEST,c1,0000").unwrap();
    let result = PrivacyParser.parse(f.path());
    assert!(result.is_err(), "empty timestamp should return Err, not panic");
    match result.unwrap_err() {
        glean_core::error::GleanError::CsvError(_) => {}
        other => panic!("expected CsvError, got {:?}", other),
    }
}

#[test]
fn csv_reader_tolerates_leading_utf8_bom() {
    // Some exporters (Excel-round-tripped CSVs, curl | iconv pipelines)
    // prepend a UTF-8 BOM to the first cell of the header row. The
    // csv_common helpers treat `\u{FEFF}Date` as "Date" on lookup and
    // strip the BOM off amount cells. We drive this through the Ally
    // parser (which now routes through csv_common) using a fixture
    // whose header row starts with a real UTF-8 BOM.
    //
    // bom_example.csv columns mirror Ally's (Date, Description, Amount).
    let records = AllyParser.parse(Path::new("tests/sample/import/bom_example.csv"))
        .expect("BOM-prefixed CSV must parse without error");
    assert_eq!(records.len(), 2);
    // Ally convention: bank +30.00 (deposit) → -30.00 ImportRecord (inflow).
    // The sample uses +30.00 for the first row and -10.00 for the second
    // to keep the shape simple; Ally's negation will flip both.
    assert_eq!(records[0].amount, dec!(-30.00));
    assert_eq!(records[1].amount, dec!(10.00));
}

#[test]
fn privacy_truncated_timestamp_returns_error_not_panic() {
    use std::io::Write;
    let mut f = tempfile::NamedTempFile::new().unwrap();
    writeln!(f, "uuid,settlement-uuid,type,transaction-timestamp,amount-usd,descriptor,card-uuid,card-last-four").unwrap();
    writeln!(f, "u1,s1,SALE,2026,40.00,TEST,c1,0000").unwrap();
    let result = PrivacyParser.parse(f.path());
    assert!(result.is_err(), "truncated timestamp should return Err, not panic");
    match result.unwrap_err() {
        glean_core::error::GleanError::CsvError(_) => {}
        other => panic!("expected CsvError, got {:?}", other),
    }
}

// Citi
#[test]
fn citi_detects_institution() {
    let headers = vec![
        "Status".into(), "Date".into(), "Description".into(),
        "Debit".into(), "Credit".into(), "Member Name".into(),
    ];
    assert_eq!(
        detect_institution(std::path::Path::new("citi.csv"), &headers),
        Institution::Citi
    );
}

#[test]
fn citi_parses_four_rows() {
    let records = CitiParser.parse(Path::new("tests/sample/import/citi.csv")).unwrap();
    assert_eq!(records.len(), 4);
}

#[test]
fn citi_debit_is_outflow() {
    let records = CitiParser.parse(Path::new("tests/sample/import/citi.csv")).unwrap();
    let grocermart = records.iter().find(|r| r.payee.contains("CORNER GROCERY") && r.amount > dec!(0)).unwrap();
    assert_eq!(grocermart.amount, dec!(185.00));
    assert_eq!(grocermart.date, d(2026, 3, 17));
}

#[test]
fn citi_credit_is_inflow() {
    let records = CitiParser.parse(Path::new("tests/sample/import/citi.csv")).unwrap();
    let autopay = records.iter().find(|r| r.payee.contains("AUTOPAY")).unwrap();
    assert_eq!(autopay.amount, dec!(-150.00));
}

#[test]
fn citi_refund_credit_is_inflow() {
    let records = CitiParser.parse(Path::new("tests/sample/import/citi.csv")).unwrap();
    let refund = records.iter().find(|r| r.payee.contains("CORNER GROCERY") && r.amount < dec!(0)).unwrap();
    assert_eq!(refund.amount, dec!(-15.00));
}

// ── New parsers: Square, Zelle, Ally, Wealthfront, SoFi, Capital One PDF, Fidelity PDF ──

// Square
#[test]
fn square_detects_institution() {
    let h = headers("Date,Time,Time Zone,Gross Sales,Discounts,Net Sales,Gift Card Sales,Tax,Tip,Partial Refunds,Total Collected,Source,Card,Card Entry Methods,Cash,Square Gift Card,Other Tender,Other Tender Type,Other Tender Note,Fees,Net Total,Transaction ID,Payment ID,Card Brand,PAN Suffix,Device Name,Staff Name,Staff ID,Details,Description,Event Type,Location,Dining Option,Customer ID,Customer Name,Customer Reference ID,Device Nickname,Deposit ID,Deposit Date,Deposit Details,Fee Percentage Rate,Fee Fixed Rate,Refund Reason,Discount Name,Transaction Status");
    assert_eq!(detect_institution(Path::new("square.csv"), &h), Institution::Square);
}

#[test]
fn square_parses_three_rows() {
    let records = SquareParser.parse(Path::new("tests/sample/import/square.csv")).unwrap();
    assert_eq!(records.len(), 3);
}

#[test]
fn square_sale_is_inflow() {
    // Square Net Total positive (sale) → merchant inflow → ImportRecord negative
    let records = SquareParser.parse(Path::new("tests/sample/import/square.csv")).unwrap();
    let lemonade = records.iter().find(|r| r.payee.contains("Lemonade x 10")).unwrap();
    assert_eq!(lemonade.amount, dec!(-35.00));
    assert_eq!(lemonade.date, d(2026, 3, 7));
}

#[test]
fn square_refund_is_outflow() {
    // A refund prints a negative Net Total: money leaves the merchant account.
    // Square negates it to an outflow (positive), the inverse of a sale.
    // The second sale row stays an inflow.
    let records = SquareParser.parse(Path::new("tests/sample/import/square.csv")).unwrap();
    let refund = records.iter().find(|r| r.payee.contains("Refund")).unwrap();
    assert_eq!(refund.amount, dec!(10.00));
    let cookies = records.iter().find(|r| r.payee.contains("Cookies")).unwrap();
    assert_eq!(cookies.amount, dec!(-10.00));
}

// Zelle
#[test]
fn zelle_detects_institution() {
    let h = headers("Date,Description,Type,Amount");
    assert_eq!(detect_institution(Path::new("zelle.csv"), &h), Institution::Zelle);
}

#[test]
fn zelle_parses_three_rows() {
    let records = ZelleParser.parse(Path::new("tests/sample/import/zelle.csv")).unwrap();
    assert_eq!(records.len(), 3);
}

#[test]
fn zelle_sent_is_outflow() {
    // "Sent" row with CSV amount -60.00 → negate → ImportRecord +60.00 (outflow)
    let records = ZelleParser.parse(Path::new("tests/sample/import/zelle.csv")).unwrap();
    let neighbor = records.iter().find(|r| r.payee.contains("NEIGHBOR")).unwrap();
    assert_eq!(neighbor.amount, dec!(60.00));
    assert_eq!(neighbor.date, d(2026, 3, 5));
}

#[test]
fn zelle_received_is_inflow() {
    // "Received" row with CSV amount +200.00 → negate → ImportRecord -200.00 (inflow)
    let records = ZelleParser.parse(Path::new("tests/sample/import/zelle.csv")).unwrap();
    let relative = records.iter().find(|r| r.payee.contains("SAMPLE RELATIVE")).unwrap();
    assert_eq!(relative.amount, dec!(-200.00));
}

// Ally
#[test]
fn ally_detects_institution() {
    let h = headers(" Date, Time, Amount, Type, Description");
    assert_eq!(detect_institution(Path::new("ally.csv"), &h), Institution::Ally);
}

#[test]
fn ally_parses_three_rows() {
    let records = AllyParser.parse(Path::new("tests/sample/import/ally.csv")).unwrap();
    assert_eq!(records.len(), 3);
}

#[test]
fn ally_withdrawal_is_outflow() {
    // CSV -120.00 (withdrawal) → negate → +120.00 (outflow)
    let records = AllyParser.parse(Path::new("tests/sample/import/ally.csv")).unwrap();
    let grocermart = records.iter().find(|r| r.payee.contains("CORNER GROCERY")).unwrap();
    assert_eq!(grocermart.amount, dec!(120.00));
    assert_eq!(grocermart.date, d(2026, 3, 5));
}

#[test]
fn ally_deposit_is_inflow() {
    // CSV +2100.00 (deposit) → negate → -2100.00 (inflow)
    let records = AllyParser.parse(Path::new("tests/sample/import/ally.csv")).unwrap();
    let payroll = records.iter().find(|r| r.payee.contains("PAYROLL")).unwrap();
    assert_eq!(payroll.amount, dec!(-2100.00));
}

// Wealthfront
#[test]
fn wealthfront_detects_institution() {
    let h = headers("Date,Amount,Category,Description");
    assert_eq!(detect_institution(Path::new("wealthfront.csv"), &h), Institution::Wealthfront);
}

#[test]
fn wealthfront_parses_four_rows() {
    let records = WealthfrontParser.parse(Path::new("tests/sample/import/wealthfront.csv")).unwrap();
    assert_eq!(records.len(), 4);
}

#[test]
fn wealthfront_deposit_is_inflow() {
    // CSV +800.00 → negate → -800.00 (inflow)
    let records = WealthfrontParser.parse(Path::new("tests/sample/import/wealthfront.csv")).unwrap();
    let deposit = records.iter().find(|r| r.payee.contains("ACH Deposit")).unwrap();
    assert_eq!(deposit.amount, dec!(-800.00));
    assert_eq!(deposit.date, d(2026, 3, 1));
}

#[test]
fn wealthfront_fee_is_outflow() {
    // CSV -10.00 (fee) → negate → +10.00 (outflow)
    let records = WealthfrontParser.parse(Path::new("tests/sample/import/wealthfront.csv")).unwrap();
    let fee = records.iter().find(|r| r.payee.contains("Advisory Fee")).unwrap();
    assert_eq!(fee.amount, dec!(10.00));
}

#[test]
fn wealthfront_dividend_is_inflow() {
    let records = WealthfrontParser.parse(Path::new("tests/sample/import/wealthfront.csv")).unwrap();
    let div = records.iter().find(|r| r.payee.contains("Dividend")).unwrap();
    assert_eq!(div.amount, dec!(-5.00));
}

// SoFi
#[test]
fn sofi_detects_institution() {
    let h = headers("Date,Description,Type,Amount,Running Balance");
    assert_eq!(detect_institution(Path::new("sofi.csv"), &h), Institution::Sofi);
}

#[test]
fn sofi_parses_three_rows() {
    let records = SofiParser.parse(Path::new("tests/sample/import/sofi.csv")).unwrap();
    assert_eq!(records.len(), 3);
}

#[test]
fn sofi_debit_is_outflow() {
    // CSV -80.00 → negate → +80.00 (outflow)
    let records = SofiParser.parse(Path::new("tests/sample/import/sofi.csv")).unwrap();
    let webshop = records.iter().find(|r| r.payee.contains("WEBSHOP")).unwrap();
    assert_eq!(webshop.amount, dec!(80.00));
    assert_eq!(webshop.date, d(2026, 3, 5));
}

#[test]
fn sofi_credit_is_inflow() {
    // CSV +1100.00 → negate → -1100.00 (inflow)
    let records = SofiParser.parse(Path::new("tests/sample/import/sofi.csv")).unwrap();
    let payroll = records.iter().find(|r| r.payee.contains("PAYROLL")).unwrap();
    assert_eq!(payroll.amount, dec!(-1100.00));
}

// Capital One PDF
#[test]
fn capital_one_pdf_parses_five_rows() {
    let text = std::fs::read_to_string("tests/sample/import/capital_one_layout.txt").unwrap();
    let records = CapitalOnePdfParser.parse_text(&text).unwrap();
    assert_eq!(records.len(), 5);
}

#[test]
fn capital_one_pdf_charge_is_outflow() {
    let text = std::fs::read_to_string("tests/sample/import/capital_one_layout.txt").unwrap();
    let records = CapitalOnePdfParser.parse_text(&text).unwrap();
    let webshop = records.iter().find(|r| r.payee.contains("WEBSHOP")).unwrap();
    assert_eq!(webshop.amount, dec!(20.00));
    assert_eq!(webshop.date, d(2026, 2, 3));
}

#[test]
fn capital_one_pdf_payment_is_inflow() {
    let text = std::fs::read_to_string("tests/sample/import/capital_one_layout.txt").unwrap();
    let records = CapitalOnePdfParser.parse_text(&text).unwrap();
    let pay = records.iter().find(|r| r.payee.contains("PAYMENT")).unwrap();
    assert_eq!(pay.amount, dec!(-400.00));
}

// Fidelity PDF
#[test]
fn fidelity_pdf_parses_five_rows() {
    let text = std::fs::read_to_string("tests/sample/import/fidelity_layout.txt").unwrap();
    let records = FidelityPdfParser.parse_text(&text).unwrap();
    assert_eq!(records.len(), 5);
}

#[test]
fn fidelity_pdf_dividend_is_inflow() {
    // PDF shows +25.00 (cash in) → negate → -25.00 (inflow)
    let text = std::fs::read_to_string("tests/sample/import/fidelity_layout.txt").unwrap();
    let records = FidelityPdfParser.parse_text(&text).unwrap();
    let div = records.iter().find(|r| r.payee.contains("DIVIDEND")).unwrap();
    assert_eq!(div.amount, dec!(-25.00));
    assert_eq!(div.date, d(2026, 2, 3));
}

#[test]
fn fidelity_pdf_buy_is_outflow() {
    // PDF shows -760.00 (cash out) → negate → +760.00 (outflow)
    let text = std::fs::read_to_string("tests/sample/import/fidelity_layout.txt").unwrap();
    let records = FidelityPdfParser.parse_text(&text).unwrap();
    let buy = records.iter().find(|r| r.payee.contains("YOU BOUGHT")).unwrap();
    assert_eq!(buy.amount, dec!(760.00));
}

// ── CurrencyConfig serde + config_writer currency tests ──────────────────────

mod currency_config_tests {
    use glean_core::models::config::{CurrencyConfig, ConfigPatch, GleanConfig};
    use glean_core::models::config_writer::apply_patch;
    use tempfile::NamedTempFile;

    fn minimal_toml() -> &'static str {
        r#"[tithing]
base_accounts = ["income:salary"]
exclude_accounts = []
rate = 0.10

[sync]
journal_dir = "/test/journal"
cache_path = ":memory:"
"#
    }

    #[test]
    fn currency_config_defaults_to_usd() {
        // Empty [currency] section — serde defaults kick in
        let toml_str = format!("{}\n[currency]\n", minimal_toml());
        let config: GleanConfig = toml::from_str(&toml_str).unwrap();
        assert_eq!(config.currency.base, "USD");
        assert!(config.currency.known.is_empty());
    }

    #[test]
    fn currency_config_serde_roundtrip() {
        let original = CurrencyConfig {
            base: "EUR".to_string(),
            known: vec!["USD".to_string(), "EUR".to_string()],
        };
        let serialized = toml::to_string(&original).unwrap();
        let deserialized: CurrencyConfig = toml::from_str(&serialized).unwrap();
        assert_eq!(deserialized.base, "EUR");
        assert_eq!(deserialized.known, vec!["USD".to_string(), "EUR".to_string()]);
    }

    #[test]
    fn apply_patch_currency_base_creates_section() {
        let mut f = NamedTempFile::new().unwrap();
        std::io::Write::write_all(&mut f, minimal_toml().as_bytes()).unwrap();
        let patch = ConfigPatch {
            tithing_rate: None,
            tithing_base_accounts: None,
            tithing_exclude_accounts: None,
            tithing_paid_accounts:    None,
            import_accounts: None,
            rules: None,
            currency_base: Some("EUR".to_string()),
            currency_known: None,
            void_keep_precedence: None,
            void_window_days: None,
            envelopes: None,
            envelope_allocations: None,
            custom_parsers: None,
            recurring: None,
            views: None,
            buckets: None,
        };
        apply_patch(f.path(), &patch).unwrap();
        let result = std::fs::read_to_string(f.path()).unwrap();
        assert!(result.contains("base = \"EUR\""), "expected 'base = \"EUR\"' in:\n{}", result);
    }

    #[test]
    fn apply_patch_currency_known_round_trips() {
        let mut f = NamedTempFile::new().unwrap();
        std::io::Write::write_all(&mut f, minimal_toml().as_bytes()).unwrap();
        let patch = ConfigPatch {
            tithing_rate: None,
            tithing_base_accounts: None,
            tithing_exclude_accounts: None,
            tithing_paid_accounts:    None,
            import_accounts: None,
            rules: None,
            currency_base: None,
            currency_known: Some(vec!["USD".to_string(), "EUR".to_string()]),
            void_keep_precedence: None,
            void_window_days: None,
            envelopes: None,
            envelope_allocations: None,
            custom_parsers: None,
            recurring: None,
            views: None,
            buckets: None,
        };
        apply_patch(f.path(), &patch).unwrap();
        let result = std::fs::read_to_string(f.path()).unwrap();
        assert!(result.contains("\"USD\""), "expected USD in known:\n{}", result);
        assert!(result.contains("\"EUR\""), "expected EUR in known:\n{}", result);
    }
}

// ── dedup must not collide on shared expense categories across institutions ──
#[test]
fn no_false_duplicate_on_shared_category_across_cards() {
    // Two different cards each have a $50 groceries charge on the same day.
    // Once rules categorize BOTH to expenses:food:groceries, that shared category
    // must NOT make the second look like a duplicate of the first.
    let tmp = tempdir().unwrap();
    let data_dir = tmp.path().join("data");
    fs::create_dir_all(data_dir.join("2026")).unwrap();
    fs::copy("tests/sample/glean.toml", data_dir.join("glean.toml")).unwrap();
    fs::copy("tests/sample/accounts.journal", data_dir.join("accounts.journal")).unwrap();
    // Existing: an Amex charge already categorized to groceries.
    let journal = "2026-03-15 * Green Market\n    ; glean-id: aaaaaaaa-aaaa-4aaa-baaa-aaaaaaaaaaaa\n    expenses:food:groceries        $50.00\n    liabilities:credit:amex       -$50.00\n";
    fs::write(data_dir.join("2026").join("03-march.journal"), journal).unwrap();
    let store = GleanStore::from_dir(&data_dir).unwrap();

    // Candidate: a DIFFERENT card (Citi), same amount+date, also categorized to groceries.
    let record = ImportRecord {
        date: chrono::NaiveDate::from_ymd_opt(2026, 3, 15).unwrap(),
        payee: "CORNER GROCERY".to_string(),
        amount: dec!(50.00),
        raw_row: 2,
        source_line: 2,
        notes: None,
    };
    let mut tx = build_transaction(&record, &Institution::Citi, &ImportConfig::default(), "citi.csv");
    for p in tx.postings.iter_mut() {
        if p.account == "expenses:uncategorized" {
            p.account = "expenses:food:groceries".to_string();
        }
    }
    let dupes = store.find_import_duplicates(&[tx], &inst_acct(Institution::Citi)).unwrap();
    assert!(dupes.is_empty(), "shared expense category across two cards must NOT be a duplicate");
}

// ── occurrence-aware dedup: count identical charges, skip only as many as exist ──
//
// hledger model: dedup key = (balance-sheet account, ~date, |amount|). For each key
// import max(0, incoming - existing). Genuinely-identical repeats (two $5.50 transit
// fares the same day) must survive; only true re-imports of already-present charges
// are skipped.

/// Helper: a tmp data dir seeded with the fixture config, optional journal body.
fn occ_data_dir(journal_2026_03: Option<&str>) -> (tempfile::TempDir, std::path::PathBuf) {
    let tmp = tempdir().unwrap();
    let data_dir = tmp.path().join("data");
    fs::create_dir_all(data_dir.join("2026")).unwrap();
    fs::copy("tests/sample/glean.toml", data_dir.join("glean.toml")).unwrap();
    fs::copy("tests/sample/accounts.journal", data_dir.join("accounts.journal")).unwrap();
    if let Some(body) = journal_2026_03 {
        fs::write(data_dir.join("2026").join("03-march.journal"), body).unwrap();
    }
    (tmp, data_dir)
}

/// Helper: an Amex $5.50 transit charge on the given day.
fn transit_amex(day: u32, row: usize) -> glean_core::models::transaction::Transaction {
    let rec = ImportRecord {
        date:    chrono::NaiveDate::from_ymd_opt(2026, 3, day).unwrap(),
        payee:   "SAMPLE TRANSIT".to_string(),
        amount:  dec!(5.50),
        raw_row: row,
        source_line: row,
        notes: None,
    };
    build_transaction(&rec, &Institution::Amex, &ImportConfig::default(), "amex.csv")
}

#[test]
fn occ_two_identical_incoming_both_import_when_ledger_empty() {
    // Ledger has no transit charge. Two genuinely-identical fares in one batch → both import.
    let (_tmp, data_dir) = occ_data_dir(None);
    let store = GleanStore::from_dir(&data_dir).unwrap();
    let dupes = store.find_import_duplicates(&[transit_amex(15, 2), transit_amex(15, 3)], &sample_inst_acct(Institution::Amex)).unwrap();
    assert!(dupes.is_empty(), "two identical fresh charges must both import (0 dupes)");
}

#[test]
fn occ_imports_surplus_when_ledger_has_one() {
    // RED: ledger already has ONE $5.50 transit; the statement lists TWO (real day had two).
    // Exactly ONE is a duplicate of the single existing; the second must import.
    // Pre-fix both matched the lone existing → both dropped (dupes.len()==2).
    let journal = "2026-03-15 * SAMPLE TRANSIT\n    ; glean-id: bbbbbbbb-bbbb-4bbb-bbbb-bbbbbbbbbbbb\n    expenses:uncategorized        $5.50\n    liabilities:credit:amex      -$5.50\n";
    let (_tmp, data_dir) = occ_data_dir(Some(journal));
    let store = GleanStore::from_dir(&data_dir).unwrap();
    let dupes = store.find_import_duplicates(&[transit_amex(15, 2), transit_amex(15, 3)], &sample_inst_acct(Institution::Amex)).unwrap();
    assert_eq!(dupes.len(), 1, "one of two incoming should match the single existing; the other imports");
}

#[test]
fn occ_imports_surplus_at_higher_count() {
    // RED: ledger has TWO existing; incoming has THREE → exactly 2 dupes, 1 imports.
    let journal = "2026-03-15 * SAMPLE TRANSIT\n    ; glean-id: cccccccc-cccc-4ccc-bccc-cccccccccccc\n    expenses:uncategorized        $5.50\n    liabilities:credit:amex      -$5.50\n\n2026-03-15 * SAMPLE TRANSIT\n    ; glean-id: dddddddd-dddd-4ddd-bddd-dddddddddddd\n    expenses:uncategorized        $5.50\n    liabilities:credit:amex      -$5.50\n";
    let (_tmp, data_dir) = occ_data_dir(Some(journal));
    let store = GleanStore::from_dir(&data_dir).unwrap();
    let dupes = store.find_import_duplicates(&[transit_amex(15, 2), transit_amex(15, 3), transit_amex(15, 4)], &sample_inst_acct(Institution::Amex)).unwrap();
    assert_eq!(dupes.len(), 2, "two existing consume two incoming; the third surplus imports");
}

#[test]
fn occ_full_reimport_skips_all_when_counts_match() {
    // Guard: ledger has TWO identical; re-importing the same TWO skips both (true re-import).
    let journal = "2026-03-15 * SAMPLE TRANSIT\n    ; glean-id: eeeeeeee-eeee-4eee-beee-eeeeeeeeeeee\n    expenses:uncategorized        $5.50\n    liabilities:credit:amex      -$5.50\n\n2026-03-15 * SAMPLE TRANSIT\n    ; glean-id: ffffffff-ffff-4fff-bfff-ffffffffffff\n    expenses:uncategorized        $5.50\n    liabilities:credit:amex      -$5.50\n";
    let (_tmp, data_dir) = occ_data_dir(Some(journal));
    let store = GleanStore::from_dir(&data_dir).unwrap();
    let dupes = store.find_import_duplicates(&[transit_amex(15, 2), transit_amex(15, 3)], &sample_inst_acct(Institution::Amex)).unwrap();
    assert_eq!(dupes.len(), 2, "re-import of both already-present charges flags both");
}

#[test]
fn occ_window_tolerates_one_day_drift() {
    // Window-pin guard (locks in ±1-day over exact-date): ledger has the charge on
    // 03-05; an overlapping re-import lists the SAME charge a day later (pending→posted
    // drift) on 03-06. It must still be caught as a duplicate, not silently re-imported.
    // This test passes today and FAILS under exact-date matching — it documents the choice.
    let journal = "2026-03-05 * SAMPLE TRANSIT\n    ; glean-id: 11111111-1111-4111-b111-111111111111\n    expenses:uncategorized        $5.50\n    liabilities:credit:amex      -$5.50\n";
    let (_tmp, data_dir) = occ_data_dir(Some(journal));
    let store = GleanStore::from_dir(&data_dir).unwrap();
    let dupes = store.find_import_duplicates(&[transit_amex(6, 2)], &sample_inst_acct(Institution::Amex)).unwrap();
    assert_eq!(dupes.len(), 1, "a one-day-drifted re-import of an existing charge is a duplicate");
}

#[test]
fn occ_window_does_not_double_count_clustered_identical_amounts() {
    // Real-data case (a $3100 transfer recurring on 09-30, 10-01, 10-02): the SAME
    // identical-amount charge lands on three CONSECUTIVE days, all already in the
    // ledger. A full re-import lists the same three — in descending date order, the
    // way bank CSVs export. With a ±1-day window and greedy earliest-first
    // consumption, each candidate steals a neighbour's exact-date row and one is
    // stranded as a spurious "new" charge — which would double-count. Preferring the
    // EXACT-date match before any ±1-day fallback keeps all three aligned → 0 new.
    let journal = "\
2026-03-14 * SAMPLE TRANSIT\n    ; glean-id: 20000000-0000-4000-a000-000000000001\n    expenses:uncategorized        $5.50\n    liabilities:credit:amex      -$5.50\n2026-03-15 * SAMPLE TRANSIT\n    ; glean-id: 20000000-0000-4000-a000-000000000002\n    expenses:uncategorized        $5.50\n    liabilities:credit:amex      -$5.50\n2026-03-16 * SAMPLE TRANSIT\n    ; glean-id: 20000000-0000-4000-a000-000000000003\n    expenses:uncategorized        $5.50\n    liabilities:credit:amex      -$5.50\n";
    let (_tmp, data_dir) = occ_data_dir(Some(journal));
    let store = GleanStore::from_dir(&data_dir).unwrap();
    // Descending order, exactly as the bank CSV emits them.
    let dupes = store.find_import_duplicates(&[transit_amex(16, 2), transit_amex(15, 3), transit_amex(14, 4)], &sample_inst_acct(Institution::Amex)).unwrap();
    assert_eq!(dupes.len(), 3, "three identical charges on consecutive days, all already present, are all duplicates");
}

// ── dedup must consider DIRECTION: a refund is not a duplicate of its charge ──
#[test]
fn no_false_duplicate_for_refund_of_a_charge() {
    // A $50 charge (outflow → liabilities:credit:amex -$50) is already in the ledger.
    // A $50 refund the next day (inflow → liabilities:credit:amex +$50) has the SAME
    // account and magnitude but the OPPOSITE direction — it is a distinct money
    // movement, never the charge re-imported. Matching on absolute amount wrongly
    // collapses them; the dedup must match signed amounts.
    let tmp = tempdir().unwrap();
    let data_dir = tmp.path().join("data");
    fs::create_dir_all(data_dir.join("2026")).unwrap();
    fs::copy("tests/sample/glean.toml", data_dir.join("glean.toml")).unwrap();
    fs::copy("tests/sample/accounts.journal", data_dir.join("accounts.journal")).unwrap();
    let journal = "2026-03-15 * Some Store\n    ; glean-id: 90000000-0000-4000-a000-000000000001\n    expenses:uncategorized        $50.00\n    liabilities:credit:amex      -$50.00\n";
    fs::write(data_dir.join("2026").join("03-march.journal"), journal).unwrap();
    let store = GleanStore::from_dir(&data_dir).unwrap();
    let refund = ImportRecord {
        date:    chrono::NaiveDate::from_ymd_opt(2026, 3, 16).unwrap(),
        payee:   "Some Store REFUND".to_string(),
        amount:  dec!(-50.00),   // inflow → liability +$50
        raw_row: 2,
        source_line: 2,
        notes: None,
    };
    let tx = build_transaction(&refund, &Institution::Amex, &ImportConfig::default(), "amex.csv");
    let dupes = store.find_import_duplicates(&[tx], &inst_acct(Institution::Amex)).unwrap();
    assert!(dupes.is_empty(),
        "a refund must not be deduped against the same-amount charge (opposite direction)");
}

// ── A:A-STORE-1 — the journal append must not corrupt the previous block ──────

#[test]
fn a_store_1_append_to_file_without_trailing_newline() {
    // Report A:A-STORE-1. `write_transactions` opened the journal with
    // `OpenOptions::append` and wrote the block straight on, so a file whose
    // last byte is not `\n` had the two transactions merged into one
    // unreadable line and the whole journal stopped parsing.
    let tmp = tempdir().unwrap();
    let journal_path = tmp.path().join("2026").join("03-march.journal");
    fs::create_dir_all(journal_path.parent().unwrap()).unwrap();
    fs::write(
        &journal_path,
        "2026-03-10 * RENT\n    ; glean-id: 44444444-4444-4444-b444-444444444444\n    expenses:rent                                  $50.00\n    assets:checking:chase                         -$50.00",
    )
    .unwrap();

    let record = ImportRecord {
        date:    chrono::NaiveDate::from_ymd_opt(2026, 3, 15).unwrap(),
        payee:   "AMAZON.COM".to_string(),
        amount:  dec!(50.00),
        raw_row: 2,
        source_line: 2,
        notes: None,
    };
    let tx = build_transaction(&record, &Institution::ChaseSapphire, &ImportConfig::default(), "test.csv");
    write_transactions(&[tx], &journal_path).unwrap();

    let text = fs::read_to_string(&journal_path).unwrap();
    assert!(
        !text.contains("-$50.002026-03-15"),
        "the appended header was glued onto the previous posting:\n{text}"
    );
    let parsed = parse_journal_file(&journal_path, journal_path.parent().unwrap()).unwrap();
    assert_eq!(parsed.len(), 2, "both transactions must be parseable after the append");
}

#[test]
fn a_store_1_append_does_not_accumulate_blank_lines() {
    // The separator fix must be idempotent: repeated appends to a well-formed
    // journal must not grow a run of blank lines between blocks.
    let tmp = tempdir().unwrap();
    let journal_path = tmp.path().join("test.journal");
    let make_tx = |payee: &str| {
        let record = ImportRecord {
            date: chrono::NaiveDate::from_ymd_opt(2026, 3, 15).unwrap(),
            payee: payee.to_string(), amount: dec!(10.00), raw_row: 1, source_line: 1, notes: None
        };
        build_transaction(&record, &Institution::ChaseChecking, &ImportConfig::default(), "f.csv")
    };
    write_transactions(&[make_tx("TX1")], &journal_path).unwrap();
    write_transactions(&[make_tx("TX2")], &journal_path).unwrap();
    write_transactions(&[make_tx("TX3")], &journal_path).unwrap();

    let text = fs::read_to_string(&journal_path).unwrap();
    assert!(!text.contains("\n\n\n"), "blank lines accumulated between blocks:\n{text}");
    assert_eq!(parse_journal_file(&journal_path, journal_path.parent().unwrap()).unwrap().len(), 3);
}

// ── B:B-01 — the statement's file name is untrusted input ─────────────────────

#[test]
fn b_01_import_file_cannot_inject_journal_transactions() {
    // Report B:B-01. `import_file` is `csv_path.to_string_lossy()` — the file
    // NAME of a downloaded statement, chosen by whoever produced or sent it,
    // tab-completed by the user and handed through unexamined by the Tauri
    // file picker and by `import_folder`. It was written into the journal raw,
    // so a newline in it ended the `; glean-import-file:` comment and
    // everything after it parsed as journal source: an attacker-authored
    // transaction, pre-marked reviewed, with the genuine row swallowed.
    let tmp = tempdir().unwrap();
    let journal_path = tmp.path().join("2026").join("03-march.journal");

    let malicious_name = "stmt\n2099-12-31 * INJECTED PAYEE\n    expenses:evil                   $9999.00\n    assets:checking:chase          $-9999.00\n; x.csv"; // made-up amount
    let record = ImportRecord {
        date:    chrono::NaiveDate::from_ymd_opt(2026, 3, 22).unwrap(),
        payee:   "COFFEE".to_string(),
        amount:  dec!(4.50),
        raw_row: 2,
        source_line: 2,
        notes: None,
    };
    let tx = build_transaction(&record, &Institution::ChaseChecking, &ImportConfig::default(), malicious_name);
    write_transactions(&[tx], &journal_path).unwrap();

    let text = fs::read_to_string(&journal_path).unwrap();
    assert!(
        !text.contains("\n2099-12-31"),
        "the file name produced a physical journal header line:\n{text}"
    );

    let parsed = parse_journal_file(&journal_path, journal_path.parent().unwrap()).unwrap();
    assert_eq!(parsed.len(), 1, "exactly the one real transaction must be written");
    assert_eq!(parsed[0].payee, "COFFEE", "the genuine transaction must survive");
    assert!(
        !parsed.iter().any(|t| t.payee.contains("INJECTED")),
        "an injected transaction was parsed back out of the journal"
    );
}

#[test]
fn b_01_import_source_cannot_inject_journal_transactions() {
    // The same surface, one field over: `import_source` is derived from a
    // custom parser's `slug`, which comes from the user's glean.toml.
    let tmp = tempdir().unwrap();
    let journal_path = tmp.path().join("2026").join("03-march.journal");

    let record = ImportRecord {
        date:    chrono::NaiveDate::from_ymd_opt(2026, 3, 22).unwrap(),
        payee:   "COFFEE".to_string(),
        amount:  dec!(4.50),
        raw_row: 2,
        source_line: 2,
        notes: None,
    };
    let mut tx = build_transaction(&record, &Institution::ChaseChecking, &ImportConfig::default(), "clean.csv");
    tx.import_source = Some("csv\n2099-12-31 * INJECTED PAYEE\n    expenses:evil                   $9999.00\n    assets:checking:chase          $-9999.00\n; x".to_string()); // made-up amount
    write_transactions(&[tx], &journal_path).unwrap();

    let parsed = parse_journal_file(&journal_path, journal_path.parent().unwrap()).unwrap();
    assert_eq!(parsed.len(), 1, "exactly the one real transaction must be written");
    assert!(
        !parsed.iter().any(|t| t.payee.contains("INJECTED")),
        "an injected transaction was parsed back out of the journal"
    );
}

// ── B:B-21 — negative zero must never reach the journal ───────────────────────

#[test]
fn b_21_negative_zero_amount_renders_as_dollar_zero() {
    // Report B:B-21. A $0.00 row (a PENDING AUTH HOLD) through a negating
    // parser yields `-Decimal::ZERO`, whose sign flag `Display` prints. Neither
    // `>= Decimal::ZERO` in the builder nor `< Decimal::ZERO` in `format_amount`
    // sees it as negative, so the outflow branch was taken and `$-0.00` — a
    // form `format_amount`'s own doc comment says it never produces — was
    // written into the user's journal.
    let neg_zero = -dec!(0.00);
    assert!(
        neg_zero.is_sign_negative(),
        "precondition: `-dec!(0.00)` must carry the sign flag this bug is about"
    );

    let tmp = tempdir().unwrap();
    let journal_path = tmp.path().join("2026").join("03-march.journal");
    let record = ImportRecord {
        date:    chrono::NaiveDate::from_ymd_opt(2026, 3, 20).unwrap(),
        payee:   "PENDING AUTH HOLD".to_string(),
        amount:  neg_zero,
        raw_row: 2,
        source_line: 2,
        notes: None,
    };
    let tx = build_transaction(&record, &Institution::ChaseChecking, &ImportConfig::default(), "test.csv");
    write_transactions(&[tx], &journal_path).unwrap();

    let text = fs::read_to_string(&journal_path).unwrap();
    assert!(
        !text.contains("$-0.00") && !text.contains("-$0.00"),
        "a negative zero was written into the journal:\n{text}"
    );
    assert!(text.contains("$0.00"), "the zero amount should render as $0.00:\n{text}");

    // hledger accepts `$0.00`; glean's own parser must round-trip it.
    let parsed = parse_journal_file(&journal_path, journal_path.parent().unwrap()).unwrap();
    assert_eq!(parsed.len(), 1);
    assert!(parsed[0].postings.iter().all(|p| p.amount.is_zero()));
}
/// Helper: one transaction whose two posting amounts are set exactly, so
/// `format_amount` can be exercised at values no parser would produce.
fn tx_with_posting_amounts(
    payee: &str,
    first: rust_decimal::Decimal,
    second: rust_decimal::Decimal,
) -> glean_core::models::transaction::Transaction {
    let record = ImportRecord {
        date:    d(2026, 3, 20),
        payee:   payee.to_string(),
        amount:  dec!(1.00),
        raw_row: 2,
        source_line: 2,
        notes: None,
    };
    let mut tx = build_transaction(
        &record,
        &Institution::ChaseChecking,
        &ImportConfig::default(),
        "test.csv",
    );
    assert_eq!(tx.postings.len(), 2, "builder is expected to make a two-leg transaction");
    tx.postings[0].amount = first;
    tx.postings[1].amount = second;
    tx
}

#[test]
fn b_21_format_amount_rounds_before_testing_the_sign() {
    // The other half of B:B-21. `is_sign_negative() && !is_zero()` asks about
    // the amount as given, but what lands in the journal is `round_dp(2)` of
    // it. Any sub-cent debit — an FX fee, an interest accrual, the remainder
    // of a split — is negative and non-zero, so it took the `-$…` branch and
    // the rounding then flattened it to `-$0.00`: precisely the form
    // `format_amount`'s own doc comment promises it never emits, and the form
    // the frontend's `renders negative zero as $0.00 not -$0.00` test says the
    // rest of glean must never show. Round first, then read the sign of the
    // rounded value.
    let tmp = tempdir().unwrap();
    let journal_path = tmp.path().join("2026").join("03-march.journal");

    let tx = tx_with_posting_amounts("FX FEE", dec!(-0.004), dec!(0.004));
    write_transactions(&[tx], &journal_path).unwrap();

    let text = fs::read_to_string(&journal_path).unwrap();
    assert!(
        !text.contains("-$0.00") && !text.contains("$-0.00"),
        "a sub-cent amount rounded down to a signed zero:\n{text}"
    );
    assert_eq!(
        text.matches("$0.00").count(),
        2,
        "both sub-cent legs should render as a plain $0.00:\n{text}"
    );

    // hledger accepts `$0.00`; glean's own parser must round-trip it.
    let parsed = parse_journal_file(&journal_path, journal_path.parent().unwrap()).unwrap();
    assert_eq!(parsed.len(), 1);
    assert!(parsed[0].postings.iter().all(|p| p.amount.is_zero()));
}

#[test]
fn b_21_rounding_of_ordinary_negatives_is_unchanged_by_the_sign_fix() {
    // Guard on the fix above. Moving `round_dp(2)` from *inside* the branches
    // to *before* the sign test changes `-(x.round_dp(2))` for `(-x).round_dp(2)`,
    // which is only equivalent if the rounding mode is symmetric about zero.
    // Rather than encode `rust_decimal`'s midpoint rule as an oracle, the old
    // formulation is written out here and the journal must still agree with it
    // — at midpoints and at ordinary values alike. Amounts whose rounded
    // magnitude is zero are excluded: those are exactly what the fix changes.
    //
    // Precondition, so the list cannot pass trivially: `-0.015` has to be a real
    // midpoint at 2 dp that `rust_decimal` resolves to even. If a future version
    // stopped doing that, an asymmetric rounding mode could slip through this
    // guard unnoticed — better to fail here and say so.
    assert_eq!(
        dec!(-0.015).round_dp(2).to_string(),
        "-0.02",
        "precondition: -0.015 must round half-to-even at 2 dp for this guard to have teeth"
    );

    for amount in [
        dec!(-0.006),
        dec!(-0.015),
        dec!(-0.125),
        dec!(-1.005),
        dec!(-12.345),
        dec!(-12.355),
    ] {
        let expected = format!("-${}", (-amount).round_dp(2));
        assert_ne!(expected, "-$0.00", "test data must not include a rounded zero");

        let tmp = tempdir().unwrap();
        let journal_path = tmp.path().join("2026").join("03-march.journal");
        let tx = tx_with_posting_amounts("ROUNDING", amount, -amount);
        write_transactions(&[tx], &journal_path).unwrap();

        let text = fs::read_to_string(&journal_path).unwrap();
        assert!(
            text.contains(&expected),
            "rounding of {amount} moved: expected {expected} in\n{text}"
        );
    }
}


// ── A:A-STORE-2 ≡ B:B-02 — import_commit never rebuilt the cache ──────────────
//
// Neither `import_commit` nor `import_commit_with_overrides` refreshed the
// SQLite cache, while every other journal mutation in `store.rs` does. The CLI
// opens a fresh store per invocation and never saw it; the TUI and the Tauri app
// hold one store for a whole session, so their dashboards showed pre-import
// numbers and — worse — `import_preview` dedups against `self.conn`, so the same
// statement previewed again in the same session came back "all new" and could be
// written into the journal twice.

#[test]
fn a_store_2_second_preview_in_same_session_sees_every_row_as_duplicate() {
    let (tmp, csv_path) = setup_import_dir();
    let data_dir = tmp.path().join("data");
    let mut store = GleanStore::from_dir(&data_dir).unwrap();

    let preview1 = store.import_preview(&csv_path).unwrap();
    let total = preview1.new_transactions.len() + preview1.duplicates.len();
    assert!(!preview1.new_transactions.is_empty(), "fixture must yield new rows");
    store.import_commit(&preview1).unwrap();

    // Same store, same file — a fresh process reports 0 new / all duplicate.
    let preview2 = store.import_preview(&csv_path).unwrap();
    assert!(
        preview2.new_transactions.is_empty(),
        "re-previewing the same CSV in the same session must find no new rows; got {} new",
        preview2.new_transactions.len()
    );
    assert_eq!(
        preview2.duplicates.len(),
        total,
        "every row of the re-imported CSV must be reported as a duplicate"
    );
}

#[test]
fn a_store_2_committed_transactions_are_visible_in_the_same_session() {
    let (tmp, csv_path) = setup_import_dir();
    let data_dir = tmp.path().join("data");

    let baseline = {
        let s = GleanStore::from_dir(&data_dir).unwrap();
        s.export_transactions(Some(2026), Some(3)).unwrap().len()
    };

    let mut store = GleanStore::from_dir(&data_dir).unwrap();
    let preview = store.import_preview(&csv_path).unwrap();
    let new_count = preview.new_transactions.len();
    assert!(new_count > 0, "fixture must yield new rows");
    store.import_commit(&preview).unwrap();

    let after = store.export_transactions(Some(2026), Some(3)).unwrap().len();
    assert_eq!(
        after,
        baseline + new_count,
        "the dashboard cache must see the transactions committed in this session"
    );
}

#[test]
fn a_store_2_commit_with_overrides_also_refreshes_the_cache() {
    let (tmp, csv_path) = setup_import_dir();
    let data_dir = tmp.path().join("data");
    let mut store = GleanStore::from_dir(&data_dir).unwrap();

    let preview1 = store.import_preview(&csv_path).unwrap();
    let total = preview1.new_transactions.len() + preview1.duplicates.len();
    store.import_commit_with_overrides(&preview1, &[]).unwrap();

    let preview2 = store.import_preview(&csv_path).unwrap();
    assert!(
        preview2.new_transactions.is_empty(),
        "the GUI commit path must refresh the cache too; got {} new",
        preview2.new_transactions.len()
    );
    assert_eq!(preview2.duplicates.len(), total);
}

// ── A:A-STORE-2, the error path — a commit that fails *after* the journal
//    write left the cache stale ─────────────────────────────────────────────
//
// `import_commit_full` writes the journal and only then copies the statement,
// so a statements directory it cannot write returns `Err` with the
// transactions already on disk. The store rebuilt the cache on `Ok` only, so
// the session's SQLite cache never learned about them — and `import_preview`
// dedups against that cache, so the very next preview of the same statement in
// the same session came back "all new" and would have written every row a
// second time. Exactly the `A:A-STORE-2` shape, reached through failure rather
// than through forgetting.

/// Make the default statements directory (`<data_dir>/../statements`) a regular
/// *file*, so `copy_statement`'s `create_dir_all` fails and the commit errors
/// at the step after the journal write.
fn block_statements_dir(tmp: &tempfile::TempDir) {
    fs::write(tmp.path().join("statements"), b"not a directory").unwrap();
}

#[test]
fn a_store_2_commit_that_fails_after_the_journal_write_still_refreshes_the_cache() {
    let (tmp, csv_path) = setup_import_dir();
    let data_dir = tmp.path().join("data");
    let mut store = GleanStore::from_dir(&data_dir).unwrap();

    let preview1 = store.import_preview(&csv_path).unwrap();
    let total = preview1.new_transactions.len() + preview1.duplicates.len();
    assert!(!preview1.new_transactions.is_empty(), "fixture must yield new rows");

    block_statements_dir(&tmp);
    assert!(
        store.import_commit(&preview1).is_err(),
        "an unwritable statements dir must fail the commit"
    );
    assert!(
        preview1.journal_paths[0].as_path().exists(),
        "this test only means anything if the journal really was written before \
         the statement copy failed"
    );

    // Same store, same file. The rows are in the journal, so a second preview
    // must see them — which it can only do if the cache was rebuilt.
    let preview2 = store.import_preview(&csv_path).unwrap();
    assert!(
        preview2.new_transactions.is_empty(),
        "after a commit that failed *after* writing the journal, re-previewing \
         the same CSV must find no new rows; got {} new",
        preview2.new_transactions.len()
    );
    assert_eq!(
        preview2.duplicates.len(),
        total,
        "every row of the re-previewed CSV must be reported as a duplicate"
    );
}

#[test]
fn a_store_2_failed_commit_with_overrides_also_refreshes_the_cache() {
    let (tmp, csv_path) = setup_import_dir();
    let data_dir = tmp.path().join("data");
    let mut store = GleanStore::from_dir(&data_dir).unwrap();

    let preview1 = store.import_preview(&csv_path).unwrap();
    let total = preview1.new_transactions.len() + preview1.duplicates.len();
    assert!(!preview1.new_transactions.is_empty(), "fixture must yield new rows");

    block_statements_dir(&tmp);
    assert!(
        store.import_commit_with_overrides(&preview1, &[]).is_err(),
        "the GUI commit path must fail the same way"
    );

    let preview2 = store.import_preview(&csv_path).unwrap();
    assert!(
        preview2.new_transactions.is_empty(),
        "the GUI commit path must refresh the cache on the error path too; got \
         {} new",
        preview2.new_transactions.len()
    );
    assert_eq!(preview2.duplicates.len(), total);
}


// ── Report `B:B-03` — dedup matched any balance-sheet leg, and nothing checked
//    what `[import.accounts]` pointed at ──────────────────────────────────────
//
// Two halves, per standing decision C2.
//
// (a) `find_duplicates` compared every posting whose account merely *started*
//     `assets:`/`liabilities:`, not the institution's own leg. Categorization
//     runs before dedup, so a perfectly ordinary rule pointing a payee at a
//     card account made the categorized leg eligible for matching — and a
//     genuinely new statement row was skipped as a "duplicate" of an unrelated
//     transaction on that card.
//
// (b) `[import.accounts]` accepted any account name. Point an institution at
//     `equity:opening-balances` — a legitimate hledger tree, and the natural
//     home for an opening-balance import — and dedup stopped working for that
//     institution entirely: the same file imported three times wrote three
//     copies, with no warning. The mapping is now rejected at config load.

/// A data dir with `glean.toml` (the given extra sections appended), one
/// March journal, and the chase-checking fixture CSV parked outside it.
fn setup_b03_dir(toml_extra: &str, journal: &str) -> (tempfile::TempDir, std::path::PathBuf, std::path::PathBuf) {
    let tmp = tempfile::tempdir().unwrap();
    let data_dir = tmp.path().join("data");
    fs::create_dir_all(data_dir.join("2026")).unwrap();
    fs::write(
        data_dir.join("glean.toml"),
        format!(
            r#"
[tithing]
base_accounts = ["income:salary"]
exclude_accounts = []
rate = 0.10

[sync]
journal_dir = "."
cache_path = ":memory:"
{toml_extra}
"#
        ),
    )
    .unwrap();
    fs::write(data_dir.join("2026").join("03-march.journal"), journal).unwrap();
    let csv_dest = tmp.path().join("chase_checking.csv");
    fs::copy("tests/sample/import/chase_checking.csv", &csv_dest).unwrap();
    (tmp, data_dir, csv_dest)
}

/// A $85.00 charge already on the Amex card, on the same day as the fixture's
/// CORNER GROCERY row — the amount and sign a categorized CORNER GROCERY leg would carry.
const AMEX_CHARGE_JOURNAL: &str = "\
2026-03-25 * Existing Amex charge
    ; glean-id: 00000000-0000-4000-a000-0000000000b3
    liabilities:credit:amex                       $85.00
    assets:checking:other                        -$85.00
";

#[test]
fn b_03_a_rule_pointing_at_a_card_does_not_make_a_new_row_a_duplicate() {
    // The CORNER GROCERY row is categorized to liabilities:credit:amex, which already
    // carries an unrelated $85.00 on the same day. It is a new Chase row all
    // the same — the only leg that identifies it is assets:checking:chase.
    let (_tmp, data_dir, csv_path) = setup_b03_dir(
        r#"
[[rules]]
payee_contains = "CORNER GROCERY"
account = "liabilities:credit:amex"
"#,
        AMEX_CHARGE_JOURNAL,
    );
    let store = GleanStore::from_dir(&data_dir).unwrap();
    let preview = store.import_preview(&csv_path).unwrap();

    assert_eq!(
        preview.duplicates.len(), 0,
        "no row of the statement exists on assets:checking:chase yet; duplicates: {:?}",
        preview.duplicates.iter().map(|d| d.existing_payee.as_str()).collect::<Vec<_>>(),
    );
    assert_eq!(preview.new_transactions.len(), 3, "all three rows are new");
}

#[test]
fn b_03_a_real_repeat_on_the_institution_account_is_still_a_duplicate() {
    // The control: the same $85.00 already booked on the Chase leg IS the row
    // being re-imported, and must still be skipped.
    let (_tmp, data_dir, csv_path) = setup_b03_dir(
        "",
        "\
2026-03-25 * Corner Grocery
    ; glean-id: 00000000-0000-4000-a000-0000000000b4
    expenses:food:groceries                       $85.00
    assets:checking:chase                        -$85.00
",
    );
    let store = GleanStore::from_dir(&data_dir).unwrap();
    let preview = store.import_preview(&csv_path).unwrap();

    assert_eq!(preview.duplicates.len(), 1, "the already-imported CORNER GROCERY row is a duplicate");
    assert_eq!(preview.new_transactions.len(), 2);
}

#[test]
fn b_03_an_import_account_outside_assets_or_liabilities_is_rejected_at_load() {
    let (_tmp, data_dir, _csv) = setup_b03_dir(
        r#"
[import.accounts]
chase-checking = "equity:opening-balances"
"#,
        AMEX_CHARGE_JOURNAL,
    );

    let err = GleanStore::from_dir(&data_dir)
        .err()
        .expect("an institution mapped outside the balance sheet must not load");
    assert_eq!(
        err.to_string(),
        "Config error: Invalid account in [import.accounts] for 'chase-checking': \
         'equity:opening-balances' — institution accounts must be under 'assets:' or 'liabilities:'",
    );
}

#[test]
fn b_03_an_ordinary_import_account_override_still_loads() {
    let (_tmp, data_dir, csv_path) = setup_b03_dir(
        r#"
[import.accounts]
chase-checking = "assets:checking:chase:joint"
"#,
        AMEX_CHARGE_JOURNAL,
    );
    let store = GleanStore::from_dir(&data_dir).expect("a balance-sheet override must load");
    let preview = store.import_preview(&csv_path).unwrap();
    assert!(
        preview.new_transactions.iter().all(|tx|
            tx.postings.iter().any(|p| p.account == "assets:checking:chase:joint")),
        "the override must still be the account rows are booked to",
    );
}

/// Report `A:A-DB-4` established the bare form as a real balance-sheet account:
/// an opening-balance entry most often books to a bare `assets` / `liabilities`,
/// and both the net-worth fold (`analytics::reports::in_tree`) and the transfer
/// candidate allow-list (`transfer.rs`) already count it as inside the tree.
/// `validate_import_accounts` tested for the colon, so the one account shape an
/// opening-balance import most wants was the one it refused.
#[test]
fn b_03_a_bare_balance_sheet_account_is_accepted_at_load() {
    for account in ["assets", "liabilities"] {
        let (_tmp, data_dir, _csv) = setup_b03_dir(
            &format!("\n[import.accounts]\nchase-checking = \"{account}\"\n"),
            AMEX_CHARGE_JOURNAL,
        );
        GleanStore::from_dir(&data_dir)
            .unwrap_or_else(|e| panic!("a bare {account:?} mapping must load; got {e}"));
    }
}

/// Accepting the bare root must not accept a look-alike: `assetsX` is a
/// different top-level tree, not the balance sheet. Same rule as `in_tree` —
/// equal to the root, or the root followed by a colon.
#[test]
fn b_03_a_look_alike_of_a_balance_sheet_root_is_still_rejected() {
    for account in ["assetsX", "assets_foo", "liabilitiesX", "assets-checking"] {
        let (_tmp, data_dir, _csv) = setup_b03_dir(
            &format!("\n[import.accounts]\nchase-checking = \"{account}\"\n"),
            AMEX_CHARGE_JOURNAL,
        );
        let err = GleanStore::from_dir(&data_dir)
            .err()
            .unwrap_or_else(|| panic!("{account:?} is not a balance-sheet account and must not load"));
        assert_eq!(
            err.to_string(),
            format!(
                "Config error: Invalid account in [import.accounts] for 'chase-checking': \
                 '{account}' — institution accounts must be under 'assets:' or 'liabilities:'"
            ),
        );
    }
}

// ── Report `B:B-15` — one statements destination, honoured by both paths ──────
//
// There were two rules for the same concept. `writer::statement_dest` (built-in
// institutions) computed `journal_dir/../statements/…` and never read
// `ImportConfig::statements_dir` at all, so a user who set it still had a
// verbatim copy of their bank statement written OUTSIDE the directory they
// believe is their glean data directory — the one they back up, encrypt or
// sync. `pipeline::custom_statement_dest` (custom parsers) did read it. They are
// one function now; `statements_dir` resolves against `journal_dir`, which is
// what the custom path always did and what `models/config.rs` now documents.

/// A data dir whose glean.toml carries `toml_extra`, plus the chase fixture CSV.
fn setup_b15_dir(toml_extra: &str) -> (tempfile::TempDir, std::path::PathBuf, std::path::PathBuf) {
    setup_b03_dir(toml_extra, "")
}

#[test]
fn b_15_a_built_in_institution_honours_statements_dir() {
    let (_tmp, data_dir, csv_path) = setup_b15_dir(
        r#"
[import]
statements_dir = "my-statements"
"#,
    );
    let store = GleanStore::from_dir(&data_dir).unwrap();
    let preview = store.import_preview(&csv_path).unwrap();

    assert_eq!(
        stmt_dest(&preview),
        data_dir.join("my-statements").join("20260323-chase-checking.csv"),
        "the statement copy must land where [import] statements_dir says",
    );
}

/// A data dir with one `[[import.custom_parser]]`, `statements_dir` set to
/// `statements_dir_toml` (a whole TOML line, or empty to leave it unset), and a
/// matching CSV parked outside it.
fn setup_b15_custom_dir(statements_dir_toml: &str) -> (tempfile::TempDir, std::path::PathBuf, std::path::PathBuf) {
    let tmp = tempfile::tempdir().unwrap();
    let data_dir = tmp.path().join("data");
    fs::create_dir_all(&data_dir).unwrap();
    fs::write(
        data_dir.join("glean.toml"),
        format!(
            r#"
[tithing]
base_accounts = ["income:salary"]
exclude_accounts = []
rate = 0.10

[sync]
journal_dir = "."
cache_path = ":memory:"

[import]
{statements_dir_toml}

[[import.custom_parser]]
slug             = "mybank"
display_name     = "My Bank"
filename_pattern = "mybank*.csv"
account          = "assets:checking:mybank"
date_column      = "When"
date_format      = "%Y-%m-%d"
amount_column    = "Amt"
payee_column     = "Who"
sign_convention  = "bank_positive_outflow"
"#
        ),
    )
    .unwrap();
    let csv_path = tmp.path().join("mybank1.csv");
    fs::write(&csv_path, "When,Who,Amt\n2026-03-21,CUSTOM PARSER ROW,22.22\n").unwrap(); // made-up amount
    (tmp, data_dir, csv_path)
}

#[test]
fn b_15_a_custom_parser_honours_statements_dir_the_same_way() {
    let (_tmp, data_dir, csv_path) = setup_b15_custom_dir(r#"statements_dir = "my-statements""#);
    let store = GleanStore::from_dir(&data_dir).unwrap();
    let preview = store.import_preview(&csv_path).unwrap();
    assert_eq!(preview.custom_parser_slug.as_deref(), Some("mybank"));
    assert_eq!(
        stmt_dest(&preview),
        data_dir.join("my-statements").join("20260321-mybank.csv"),
    );
}

#[test]
fn b_15_a_custom_parser_default_destination_carries_no_parent_component() {
    // The custom path used to build `journal_dir/../statements/…` literally and
    // print it that way, so the one line telling the user where their statement
    // went read `…/r03/../statements/…`.
    let (_tmp, data_dir, csv_path) = setup_b15_custom_dir("");
    let store = GleanStore::from_dir(&data_dir).unwrap();
    let preview = store.import_preview(&csv_path).unwrap();
    assert_eq!(
        stmt_dest(&preview),
        data_dir.parent().unwrap().join("statements").join("20260321-mybank.csv"),
    );
    assert!(
        !stmt_dest(&preview).components().any(|c| c == std::path::Component::ParentDir),
        "the printed destination must not contain a `..` component: {}",
        stmt_dest(&preview).display(),
    );
}

#[test]
fn b_15_the_default_destination_is_the_same_normalised_path_for_both() {
    // Unset, the destination stays what glean has always written — a
    // `statements/` sibling of the data dir — and it is spelled without a `..`
    // component on either path.
    let (_tmp, data_dir, csv_path) = setup_b15_dir("");
    let store = GleanStore::from_dir(&data_dir).unwrap();
    let preview = store.import_preview(&csv_path).unwrap();

    let expected = data_dir.parent().unwrap().join("statements").join("20260323-chase-checking.csv");
    assert_eq!(stmt_dest(&preview), expected);
    assert!(
        !stmt_dest(&preview).components().any(|c| c == std::path::Component::ParentDir),
        "the printed destination must not contain a `..` component: {}",
        stmt_dest(&preview).display(),
    );
}

// ── Report `B:B-22` — a zero-row import names no file, because none is written ─
//
// `journal_path` and `statement_dest` were `min(tx.date)` over the *new*
// transactions, falling back to `Local::now()` when there were none. Nothing was
// written, and the preview still named a journal in whatever month today happens
// to be and a statement copy stamped with today's date. Combined with a parser
// that drops every row, that is what makes a fully-dropped import read as a
// successful one. Both are `Option` now, and the CLI prints `—`.

#[test]
fn b_22_a_zero_row_preview_names_no_journal_and_no_statement() {
    let (tmp, csv_path) = setup_import_dir();
    let data_dir = tmp.path().join("data");
    let mut store = GleanStore::from_dir(&data_dir).unwrap();

    // Import everything once, so the second preview has nothing new.
    let first = store.import_preview(&csv_path).unwrap();
    assert!(!first.new_transactions.is_empty(), "fixture must yield new rows");
    assert!(!first.journal_paths.is_empty(), "a preview with rows names its journal");
    assert!(first.statement_dest.is_some(), "a preview with rows names its statement copy");
    store.import_commit(&first).unwrap();

    let empty = store.import_preview(&csv_path).unwrap();
    assert!(empty.new_transactions.is_empty(), "the same file again is all duplicates");
    assert!(
        empty.journal_paths.is_empty(),
        "nothing is written, so no journal path may be reported",
    );
    assert_eq!(
        empty.statement_dest, None,
        "nothing is written, so no statement destination may be reported",
    );
}

#[test]
fn b_22_committing_a_zero_row_preview_reports_no_paths_either() {
    let (tmp, csv_path) = setup_import_dir();
    let data_dir = tmp.path().join("data");
    let mut store = GleanStore::from_dir(&data_dir).unwrap();

    let first = store.import_preview(&csv_path).unwrap();
    store.import_commit(&first).unwrap();

    let empty = store.import_preview(&csv_path).unwrap();
    let result = store.import_commit(&empty).unwrap();
    assert_eq!(result.imported_count, 0);
    assert!(result.journal_paths.is_empty());
    assert_eq!(result.statement_path, None);
    assert_eq!(result.batch_id, None);
}

#[test]
fn institution_from_slug_round_trips_every_variant() {
    // Every variant `detect_institution` can return. Keep in sync with the enum;
    // a new variant that forgets `from_slug` fails here.
    for inst in [
        Institution::ChaseChecking, Institution::ChaseSapphire, Institution::Amex,
        Institution::Discover, Institution::CapitalOne, Institution::CapitalOnePdf,
        Institution::Venmo, Institution::Fidelity, Institution::FidelityPdf,
        Institution::Privacy, Institution::Citi, Institution::Square,
        Institution::Zelle, Institution::Ally, Institution::Wealthfront,
        Institution::Sofi,
    ] {
        assert_eq!(Institution::from_slug(inst.slug()), Some(inst.clone()), "{}", inst.slug());
    }
    assert_eq!(Institution::from_slug("nope"), None);
}

/// The preview showed the category-side posting under "Amount", so a paycheck
/// read −3900. The statement's own sign — money in positive — is the
/// institution leg, and the batch total is that leg's sum.
#[test]
fn preview_statement_amounts_have_the_statements_sign() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), "").unwrap();
    let csv = dir.path().join("chase_checking.csv");
    fs::copy(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/sample/import/chase_checking.csv"), &csv).unwrap();
    let store = GleanStore::from_dir(dir.path()).unwrap();
    let preview = store.import_preview(&csv).unwrap();
    assert_eq!(preview.institution_account, "assets:checking:chase");
    let by_payee = |p: &str| preview.new_transactions.iter().find(|t| t.payee.contains(p)).unwrap();
    assert_eq!(preview.statement_amount(by_payee("PAYROLL")), dec!(3900.00), "money in is positive");
    assert_eq!(preview.statement_amount(by_payee("CORNER GROCERY")), dec!(-85.00), "money out is negative");
    assert_eq!(preview.statement_total(), dec!(3685.00));
}

// ── An empty CSV is its own error, not "Unrecognized CSV format" ──────────

#[test]
fn an_empty_csv_is_reported_as_empty_not_unrecognized() {
    let store = GleanStore::from_dir(std::path::Path::new("tests/sample")).unwrap();
    let tmp = tempdir().unwrap();
    // Nothing, or only a UTF-8 BOM and space/tab/CR/LF: no header, no rows.
    for (name, bytes) in [("a.csv", &b""[..]), ("b.csv", b"\n\n"), ("c.csv", b"\xef\xbb\xbf  \t\r\n")] {
        let p = tmp.path().join(name);
        fs::write(&p, bytes).unwrap();
        let err = store.import_preview(&p).unwrap_err();
        assert!(matches!(err, glean_core::error::GleanError::EmptyFile(_)), "{name}: {err:?}");
        assert_eq!(err.to_string(), format!("{} is empty — nothing to import", p.display()));
    }
    // A header row is content: an unknown one is still "unrecognized".
    let p = tmp.path().join("d.csv");
    fs::write(&p, "When,What\n").unwrap();
    assert!(store.import_preview(&p).unwrap_err().to_string().contains("Unrecognized CSV format"));
}

// ── a voided transaction stays voided across a re-import ────────────────────
// The cache never holds a voided block (it is commented out), so the duplicate
// check used to be blind to it and re-importing the statement brought it back.

#[test]
fn reimporting_a_statement_does_not_resurrect_voided_rows() {
    let (tmp, csv_path) = setup_import_dir();
    let data_dir = tmp.path().join("data");
    let mut store = GleanStore::from_dir(&data_dir).unwrap();

    let preview1 = store.import_preview(&csv_path).unwrap();
    let total = preview1.new_transactions.len();
    assert!(total >= 2, "fixture must yield several rows");
    store.import_commit(&preview1).unwrap();

    // Void every row that came from the statement.
    let ids: Vec<_> = preview1.new_transactions.iter().map(|t| t.id).collect();
    store.void_many(&ids, "test", true).unwrap();

    // A fresh store (cache rebuilt from the journals) and the same store.
    for s in [GleanStore::from_dir(&data_dir).unwrap(), store] {
        let preview2 = s.import_preview(&csv_path).unwrap();
        assert_eq!(preview2.new_transactions.len(), 0, "voided rows must not come back as new");
        assert_eq!(preview2.duplicates.len(), total + preview1.duplicates.len());
        assert_eq!(preview2.duplicates.iter().filter(|d| d.voided).count(), total);
    }
}

#[test]
fn unvoiding_still_works_after_a_reimport_was_skipped() {
    let (tmp, csv_path) = setup_import_dir();
    let data_dir = tmp.path().join("data");
    let mut store = GleanStore::from_dir(&data_dir).unwrap();
    let preview1 = store.import_preview(&csv_path).unwrap();
    store.import_commit(&preview1).unwrap();
    let id = preview1.new_transactions[0].id;
    store.void_transaction(id, "test", true).unwrap();
    store.unvoid_transaction(id).unwrap();
    let preview2 = store.import_preview(&csv_path).unwrap();
    assert!(preview2.new_transactions.is_empty());
    assert!(preview2.duplicates.iter().all(|d| !d.voided), "unvoided rows are live duplicates again");
}

/// Banks often name every download the same (`transactions.csv`), so a file
/// name and line number alone do not identify a row: a later statement's line
/// 2 is a different charge. A voided row must only absorb a candidate that is
/// also the same money, or a genuinely new charge vanishes without a word.
#[test]
fn a_later_download_with_the_same_file_name_is_not_swallowed_by_voided_rows() {
    let (tmp, csv_path) = setup_import_dir();
    let data_dir = tmp.path().join("data");
    let mut store = GleanStore::from_dir(&data_dir).unwrap();
    let preview1 = store.import_preview(&csv_path).unwrap();
    store.import_commit(&preview1).unwrap();
    let ids: Vec<_> = preview1.new_transactions.iter().map(|t| t.id).collect();
    store.void_many(&ids, "test", true).unwrap();

    // Next month's download: same name, same layout, different rows.
    let later_dir = tmp.path().join("later");
    fs::create_dir_all(&later_dir).unwrap();
    let later = later_dir.join("chase_checking.csv");
    fs::write(&later, "Details,Posting Date,Description,Amount,Type,Balance,Check or Slip #\n\
        CREDIT,04/01/2026,PAYROLL DIRECT DEPOSIT,5100.00,ACH_CREDIT,5100.00,\n\
        DEBIT,04/05/2026,KING SOOPERS,-90.00,DEBIT_CARD,5010.00,\n\
        DEBIT,04/15/2026,AMAZON PRIME,-15.00,ACH_DEBIT,4995.00,\n").unwrap();

    let preview2 = store.import_preview(&later).unwrap();
    assert_eq!(preview2.new_transactions.len(), 3, "new rows on the same lines are still new");
    assert!(preview2.duplicates.iter().all(|d| !d.voided));
}

// ── statement archiving safety (same-file truncation and collision guard) ──

fn setup_paystub_dir() -> (tempfile::TempDir, std::path::PathBuf, String) {
    let tmp = tempfile::TempDir::new().unwrap();
    let data_dir = tmp.path().join("data");
    fs::create_dir_all(&data_dir).unwrap();
    fs::write(
        data_dir.join("glean.toml"),
        "[tithing]\nbase_accounts = [\"income:salary\"]\nexclude_accounts = []\nrate = 0.10\n\
         [paystub]\nperson = \"sam\"\ndeposit_account = \"assets:checking:main\"\n",
    )
    .unwrap();
    fs::copy("tests/sample/accounts.journal", data_dir.join("accounts.journal")).unwrap();
    let text = fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/sample/import/paystub_rippling_v1_2025.txt"),
    )
    .unwrap();
    (tmp, data_dir, text)
}

#[test]
fn copy_statement_same_path_preserves_csv_and_paystub_pdf_bytes() {
    // (a) CSV already at its exact archive path
    let (tmp, sample_csv) = setup_import_dir();
    let data_dir = tmp.path().join("data");
    let statements_dir = tmp.path().join("statements");
    fs::create_dir_all(&statements_dir).unwrap();
    let csv_bytes = fs::read(&sample_csv).unwrap();
    assert!(!csv_bytes.is_empty());

    let mut store = GleanStore::from_dir(&data_dir).unwrap();
    let probe = store.import_preview(&sample_csv).unwrap();
    let dest = probe.statement_dest.clone().unwrap();
    fs::write(&dest, &csv_bytes).unwrap();

    let preview = store.import_preview(&dest).unwrap();
    assert_eq!(preview.statement_dest.as_deref(), Some(dest.as_path()));
    let result = store.import_commit(&preview).unwrap();
    assert!(result.imported_count > 0);
    assert_eq!(
        fs::read(&dest).unwrap(),
        csv_bytes,
        "importing a CSV already at statement_dest must never truncate or alter it"
    );

    // (a) Paystub PDF already at its exact archive path
    let (tmp_pdf, pdf_data_dir, stub_text) = setup_paystub_dir();
    let pdf_statements = tmp_pdf.path().join("statements");
    fs::create_dir_all(&pdf_statements).unwrap();
    let pdf_bytes = b"%PDF-2.0\n% synthetic paystub fixture bytes\n%%EOF\n".to_vec();
    let pdf_dest = pdf_statements.join("20250926-paystub.pdf");
    fs::write(&pdf_dest, &pdf_bytes).unwrap();

    let mut pdf_store = GleanStore::from_dir(&pdf_data_dir).unwrap();
    let pdf_preview = pdf_store.import_preview_pdf_text(&stub_text, &pdf_dest).unwrap();
    assert_eq!(pdf_preview.statement_dest.as_deref(), Some(pdf_dest.as_path()));
    let pdf_result = pdf_store.import_commit(&pdf_preview).unwrap();
    assert_eq!(pdf_result.imported_count, 1);
    assert_eq!(
        fs::read(&pdf_dest).unwrap(),
        pdf_bytes,
        "importing a paystub PDF already at statement_dest must never truncate it to 0 bytes"
    );
}

#[test]
fn copy_statement_relative_path_preserves_source_bytes() {
    // (b) Relative path with `..` (e.g. `<data>/../statements/20250926-paystub.pdf`)
    let (tmp, data_dir, stub_text) = setup_paystub_dir();
    let statements_dir = tmp.path().join("statements");
    fs::create_dir_all(&statements_dir).unwrap();
    let pdf_bytes = b"%PDF-2.0\n% synthetic relative paystub bytes\n%%EOF\n".to_vec();
    let real_pdf = statements_dir.join("20250926-paystub.pdf");
    fs::write(&real_pdf, &pdf_bytes).unwrap();
    let rel_pdf = data_dir.join("../statements/20250926-paystub.pdf");

    let mut store = GleanStore::from_dir(&data_dir).unwrap();
    let preview = store.import_preview_pdf_text(&stub_text, &rel_pdf).unwrap();
    let result = store.import_commit(&preview).unwrap();
    assert_eq!(result.imported_count, 1);
    assert_eq!(
        fs::read(&real_pdf).unwrap(),
        pdf_bytes,
        "importing via relative ../statements/ path must not truncate source PDF"
    );

    // Also verify CSV via relative path
    let (tmp_csv, sample_csv) = setup_import_dir();
    let csv_data_dir = tmp_csv.path().join("data");
    let csv_statements = tmp_csv.path().join("statements");
    fs::create_dir_all(&csv_statements).unwrap();
    let csv_bytes = fs::read(&sample_csv).unwrap();
    let mut csv_store = GleanStore::from_dir(&csv_data_dir).unwrap();
    let probe = csv_store.import_preview(&sample_csv).unwrap();
    let dest = probe.statement_dest.clone().unwrap();
    let fname = dest.file_name().unwrap().to_os_string();
    fs::write(&dest, &csv_bytes).unwrap();
    let rel_csv = csv_data_dir.join("..").join("statements").join(fname);

    let preview = csv_store.import_preview(&rel_csv).unwrap();
    let result = csv_store.import_commit(&preview).unwrap();
    assert!(result.imported_count > 0);
    assert_eq!(fs::read(&dest).unwrap(), csv_bytes);
}

#[cfg(unix)]
#[test]
fn copy_statement_symlink_and_hardlink_preserve_source_bytes() {
    use std::os::unix::fs::symlink;

    // (c) Symlink: src is a symlink pointing to dest
    let (tmp, data_dir, stub_text) = setup_paystub_dir();
    let statements_dir = tmp.path().join("statements");
    fs::create_dir_all(&statements_dir).unwrap();
    let pdf_bytes = b"%PDF-2.0\n% synthetic symlink paystub bytes\n%%EOF\n".to_vec();
    let dest_pdf = statements_dir.join("20250926-paystub.pdf");
    fs::write(&dest_pdf, &pdf_bytes).unwrap();
    let link_pdf = tmp.path().join("inbox-link.pdf");
    symlink(&dest_pdf, &link_pdf).unwrap();

    let mut store = GleanStore::from_dir(&data_dir).unwrap();
    let preview = store.import_preview_pdf_text(&stub_text, &link_pdf).unwrap();
    let result = store.import_commit(&preview).unwrap();
    assert_eq!(result.imported_count, 1);
    assert_eq!(
        fs::read(&dest_pdf).unwrap(),
        pdf_bytes,
        "importing via symlink pointing to statement_dest must preserve bytes"
    );

    // (c2) Symlink in the opposite direction: dest is a symlink pointing to src
    let (tmp_rev, rev_data_dir, stub_text_rev) = setup_paystub_dir();
    let rev_statements = tmp_rev.path().join("statements");
    fs::create_dir_all(&rev_statements).unwrap();
    let rev_bytes = b"%PDF-2.0\n% synthetic reverse symlink paystub bytes\n%%EOF\n".to_vec();
    let rev_src = tmp_rev.path().join("real-src.pdf");
    let rev_dest_link = rev_statements.join("20250926-paystub.pdf");
    fs::write(&rev_src, &rev_bytes).unwrap();
    symlink(&rev_src, &rev_dest_link).unwrap();

    let mut rev_store = GleanStore::from_dir(&rev_data_dir).unwrap();
    let rev_preview = rev_store.import_preview_pdf_text(&stub_text_rev, &rev_src).unwrap();
    let rev_result = rev_store.import_commit(&rev_preview).unwrap();
    assert_eq!(rev_result.imported_count, 1);
    assert_eq!(
        fs::read(&rev_src).unwrap(),
        rev_bytes,
        "importing when statement_dest is a symlink to src must preserve source bytes"
    );

    // (d) Hard link: src and dest share the same inode
    let (tmp_hl, hl_data_dir, stub_text_hl) = setup_paystub_dir();
    let hl_statements = tmp_hl.path().join("statements");
    fs::create_dir_all(&hl_statements).unwrap();
    let hl_bytes = b"%PDF-2.0\n% synthetic hardlink paystub bytes\n%%EOF\n".to_vec();
    let hl_src = tmp_hl.path().join("hardlink-src.pdf");
    let hl_dest = hl_statements.join("20250926-paystub.pdf");
    fs::write(&hl_src, &hl_bytes).unwrap();
    fs::hard_link(&hl_src, &hl_dest).unwrap();

    let mut hl_store = GleanStore::from_dir(&hl_data_dir).unwrap();
    let hl_preview = hl_store.import_preview_pdf_text(&stub_text_hl, &hl_src).unwrap();
    let hl_result = hl_store.import_commit(&hl_preview).unwrap();
    assert_eq!(hl_result.imported_count, 1);
    assert_eq!(
        fs::read(&hl_src).unwrap(),
        hl_bytes,
        "importing a hard link to statement_dest must preserve source bytes"
    );
    assert_eq!(fs::read(&hl_dest).unwrap(), hl_bytes);
}

#[test]
fn copy_statement_existing_dest_identical_and_different_bytes() {
    // (e) Existing dest with identical bytes (distinct file): skips without clobbering
    let (tmp_eq, eq_data_dir, stub_text_eq) = setup_paystub_dir();
    let eq_statements = tmp_eq.path().join("statements");
    fs::create_dir_all(&eq_statements).unwrap();
    let eq_bytes = b"%PDF-2.0\n% identical archived bytes\n%%EOF\n".to_vec();
    let eq_src = tmp_eq.path().join("download-paystub.pdf");
    let eq_dest = eq_statements.join("20250926-paystub.pdf");
    fs::write(&eq_src, &eq_bytes).unwrap();
    fs::write(&eq_dest, &eq_bytes).unwrap();

    let mut eq_store = GleanStore::from_dir(&eq_data_dir).unwrap();
    let eq_preview = eq_store.import_preview_pdf_text(&stub_text_eq, &eq_src).unwrap();
    let eq_result = eq_store.import_commit(&eq_preview).unwrap();
    assert_eq!(eq_result.statement_path.as_deref(), Some(eq_dest.as_path()));
    assert_eq!(fs::read(&eq_src).unwrap(), eq_bytes);
    assert_eq!(fs::read(&eq_dest).unwrap(), eq_bytes);
    assert!(
        !eq_statements.join("20250926-paystub-2.pdf").exists(),
        "identical archived file should be skipped without creating a -2 duplicate"
    );

    // (f) Existing dest with DIFFERENT bytes (PDF): never clobbers dest, writes -2.pdf
    let (tmp_diff, diff_data_dir, stub_text_diff) = setup_paystub_dir();
    let diff_statements = tmp_diff.path().join("statements");
    fs::create_dir_all(&diff_statements).unwrap();
    let existing_bytes = b"%PDF-2.0\n% earlier archived statement bytes\n%%EOF\n".to_vec();
    let new_bytes = b"%PDF-2.0\n% newly imported statement bytes\n%%EOF\n".to_vec();
    let diff_src = tmp_diff.path().join("new-paystub.pdf");
    let diff_dest = diff_statements.join("20250926-paystub.pdf");
    fs::write(&diff_dest, &existing_bytes).unwrap();
    fs::write(&diff_src, &new_bytes).unwrap();

    let mut diff_store = GleanStore::from_dir(&diff_data_dir).unwrap();
    let diff_preview = diff_store.import_preview_pdf_text(&stub_text_diff, &diff_src).unwrap();
    let diff_result = diff_store.import_commit(&diff_preview).unwrap();
    let expected_suffixed = diff_statements.join("20250926-paystub-2.pdf");
    assert_eq!(
        diff_result.statement_path.as_deref(),
        Some(expected_suffixed.as_path()),
        "existing dest with different bytes must save to a non-colliding suffixed filename"
    );
    assert_eq!(
        fs::read(&diff_dest).unwrap(),
        existing_bytes,
        "pre-existing archived statement must never be overwritten"
    );
    assert_eq!(fs::read(&diff_src).unwrap(), new_bytes);
    assert_eq!(fs::read(&expected_suffixed).unwrap(), new_bytes);

    // (f) Also verify CSV collision with existing dest and -2 already taken -> -3.csv
    let (tmp_csv, sample_csv) = setup_import_dir();
    let csv_data_dir = tmp_csv.path().join("data");
    let csv_statements = tmp_csv.path().join("statements");
    fs::create_dir_all(&csv_statements).unwrap();
    let csv_bytes = fs::read(&sample_csv).unwrap();
    let mut csv_store = GleanStore::from_dir(&csv_data_dir).unwrap();
    let probe = csv_store.import_preview(&sample_csv).unwrap();
    let base_dest = probe.statement_dest.clone().unwrap();
    let stem = base_dest.file_stem().unwrap().to_string_lossy().to_string();
    let ext = base_dest.extension().unwrap().to_string_lossy().to_string();
    let slot_2 = csv_statements.join(format!("{stem}-2.{ext}"));
    let slot_3 = csv_statements.join(format!("{stem}-3.{ext}"));
    fs::write(&base_dest, b"earlier csv v1\n").unwrap();
    fs::write(&slot_2, b"earlier csv v2\n").unwrap();

    let res = csv_store.import_commit(&probe).unwrap();
    assert_eq!(res.statement_path.as_deref(), Some(slot_3.as_path()));
    assert_eq!(fs::read(&base_dest).unwrap(), b"earlier csv v1\n");
    assert_eq!(fs::read(&slot_2).unwrap(), b"earlier csv v2\n");
    assert_eq!(fs::read(&slot_3).unwrap(), csv_bytes);
    assert_eq!(fs::read(&sample_csv).unwrap(), csv_bytes);
}
