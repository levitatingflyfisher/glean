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
    let lunch = records.iter().find(|r| r.payee.contains("Lunch")).unwrap();
    assert_eq!(lunch.amount, dec!(20.00));
    assert_eq!(lunch.date, d(2026, 3, 8));
}

#[test]
fn venmo_received_payment_is_negative() {
    // "+ $120.00" = money received = inflow
    let records = VenmoParser.parse(Path::new("tests/sample/import/venmo.csv")).unwrap();
    let groceries = records.iter().find(|r| r.payee.contains("Shared groceries")).unwrap();
    assert_eq!(groceries.amount, dec!(-120.00));
}

fn make_record(amount: rust_decimal::Decimal) -> ImportRecord {
    ImportRecord {
        date: chrono::NaiveDate::from_ymd_opt(2026, 3, 15).unwrap(),
        payee: "SAMPLE WEBSHOP".to_string(),
        amount,
        raw_row: 2,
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
    };
    let tx = build_transaction(&record, &Institution::ChaseSapphire, &sample_import_config(), "test.csv");
    let dupes = store.find_import_duplicates(&[tx]).unwrap();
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
    };
    let tx = build_transaction(&record, &Institution::ChaseSapphire, &sample_import_config(), "test.csv");
    let dupes = store.find_import_duplicates(&[tx]).unwrap();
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
    };
    let privacy_tx = build_transaction(&privacy_record, &Institution::Privacy, &ImportConfig::default(), "privacy.csv");
    let dupes = store.find_import_duplicates(&[privacy_tx]).unwrap();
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
    };
    let tx = build_transaction(&record, &Institution::ChaseSapphire, &sample_import_config(), "test.csv");
    let dupes = store.find_import_duplicates(&[tx]).unwrap();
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
    };
    let tx = build_transaction(&record, &Institution::ChaseSapphire, &ImportConfig::default(), "test.csv");
    write_transactions(&[tx], &journal_path).unwrap();

    assert!(journal_path.exists(), "journal file should be created");
    let parsed = parse_journal_file(&journal_path).unwrap();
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
            payee: payee.to_string(), amount: dec!(10.00), raw_row: 1,
        };
        build_transaction(&record, &Institution::ChaseChecking, &ImportConfig::default(), "f.csv")
    };

    write_transactions(&[make_tx("TX1")], &journal_path).unwrap();
    write_transactions(&[make_tx("TX2")], &journal_path).unwrap();

    let parsed = parse_journal_file(&journal_path).unwrap();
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
    assert!(result.journal_path.exists(), "journal file should be written to disk");
    assert!(result.statement_path.exists(), "statement file should be copied to disk");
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
    let content = std::fs::read_to_string(&result.journal_path).unwrap();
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
    let content = std::fs::read_to_string(&result.journal_path).unwrap();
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
    let content = std::fs::read_to_string(&result.journal_path).unwrap();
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
    assert!(result.journal_path.exists());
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
            import_accounts: None,
            rules: None,
            currency_base: Some("EUR".to_string()),
            currency_known: None,
            envelopes: None,
            envelope_allocations: None,
            custom_parsers: None,
            recurring: None,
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
            import_accounts: None,
            rules: None,
            currency_base: None,
            currency_known: Some(vec!["USD".to_string(), "EUR".to_string()]),
            envelopes: None,
            envelope_allocations: None,
            custom_parsers: None,
            recurring: None,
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
    };
    let mut tx = build_transaction(&record, &Institution::Citi, &ImportConfig::default(), "citi.csv");
    for p in tx.postings.iter_mut() {
        if p.account == "expenses:uncategorized" {
            p.account = "expenses:food:groceries".to_string();
        }
    }
    let dupes = store.find_import_duplicates(&[tx]).unwrap();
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
    };
    build_transaction(&rec, &Institution::Amex, &ImportConfig::default(), "amex.csv")
}

#[test]
fn occ_two_identical_incoming_both_import_when_ledger_empty() {
    // Ledger has no transit charge. Two genuinely-identical fares in one batch → both import.
    let (_tmp, data_dir) = occ_data_dir(None);
    let store = GleanStore::from_dir(&data_dir).unwrap();
    let dupes = store.find_import_duplicates(&[transit_amex(15, 2), transit_amex(15, 3)]).unwrap();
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
    let dupes = store.find_import_duplicates(&[transit_amex(15, 2), transit_amex(15, 3)]).unwrap();
    assert_eq!(dupes.len(), 1, "one of two incoming should match the single existing; the other imports");
}

#[test]
fn occ_imports_surplus_at_higher_count() {
    // RED: ledger has TWO existing; incoming has THREE → exactly 2 dupes, 1 imports.
    let journal = "2026-03-15 * SAMPLE TRANSIT\n    ; glean-id: cccccccc-cccc-4ccc-bccc-cccccccccccc\n    expenses:uncategorized        $5.50\n    liabilities:credit:amex      -$5.50\n\n2026-03-15 * SAMPLE TRANSIT\n    ; glean-id: dddddddd-dddd-4ddd-bddd-dddddddddddd\n    expenses:uncategorized        $5.50\n    liabilities:credit:amex      -$5.50\n";
    let (_tmp, data_dir) = occ_data_dir(Some(journal));
    let store = GleanStore::from_dir(&data_dir).unwrap();
    let dupes = store.find_import_duplicates(&[transit_amex(15, 2), transit_amex(15, 3), transit_amex(15, 4)]).unwrap();
    assert_eq!(dupes.len(), 2, "two existing consume two incoming; the third surplus imports");
}

#[test]
fn occ_full_reimport_skips_all_when_counts_match() {
    // Guard: ledger has TWO identical; re-importing the same TWO skips both (true re-import).
    let journal = "2026-03-15 * SAMPLE TRANSIT\n    ; glean-id: eeeeeeee-eeee-4eee-beee-eeeeeeeeeeee\n    expenses:uncategorized        $5.50\n    liabilities:credit:amex      -$5.50\n\n2026-03-15 * SAMPLE TRANSIT\n    ; glean-id: ffffffff-ffff-4fff-bfff-ffffffffffff\n    expenses:uncategorized        $5.50\n    liabilities:credit:amex      -$5.50\n";
    let (_tmp, data_dir) = occ_data_dir(Some(journal));
    let store = GleanStore::from_dir(&data_dir).unwrap();
    let dupes = store.find_import_duplicates(&[transit_amex(15, 2), transit_amex(15, 3)]).unwrap();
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
    let dupes = store.find_import_duplicates(&[transit_amex(6, 2)]).unwrap();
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
    let dupes = store.find_import_duplicates(&[transit_amex(16, 2), transit_amex(15, 3), transit_amex(14, 4)]).unwrap();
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
    };
    let tx = build_transaction(&refund, &Institution::Amex, &ImportConfig::default(), "amex.csv");
    let dupes = store.find_import_duplicates(&[tx]).unwrap();
    assert!(dupes.is_empty(),
        "a refund must not be deduped against the same-amount charge (opposite direction)");
}
