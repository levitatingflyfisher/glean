//! Venmo statement import: both the pre-2026 export (a `Username` header on
//! line 1) and the current "Account Statement" export (a two-line preamble,
//! the header on line 3, balance and disclaimer rows with no ID).
//!
//! Every fixture here is synthetic — made-up names, ids and amounts.

use glean_core::importer::Institution;
use glean_core::importer::builder::build_transaction;
use glean_core::importer::record::ImportRecord;
use glean_core::models::config::ImportConfig;
use rust_decimal_macros::dec;

fn record(amount: rust_decimal::Decimal) -> ImportRecord {
    ImportRecord {
        date: chrono::NaiveDate::from_ymd_opt(2025, 3, 8).unwrap(),
        payee: "Casey Example".to_string(),
        amount,
        raw_row: 2,
        source_line: 2,
        notes: None,
    }
}

#[test]
fn venmo_defaults_to_the_shared_household_account() {
    // Owner decision: the household's Venmo is one shared wallet, not a
    // sub-account of checking, so it books to `assets:venmo`.
    assert_eq!(Institution::Venmo.default_account(), "assets:venmo");
    let tx = build_transaction(&record(dec!(25.00)), &Institution::Venmo, &ImportConfig::default(), "v.csv");
    assert!(tx.postings.iter().any(|p| p.account == "assets:venmo" && p.amount == dec!(-25.00)));
}

#[test]
fn venmo_account_is_still_overridable() {
    let mut config = ImportConfig::default();
    config.accounts.insert("venmo".to_string(), "assets:checking:venmo".to_string());
    let tx = build_transaction(&record(dec!(25.00)), &Institution::Venmo, &config, "v.csv");
    assert!(tx.postings.iter().any(|p| p.account == "assets:checking:venmo"));
    assert!(!tx.postings.iter().any(|p| p.account == "assets:venmo"));
}

#[test]
fn record_notes_reach_the_transaction_and_survive_the_journal() {
    // The Venmo Note no longer rides in the payee, so it must reach the
    // journal some other way. `glean-notes` is the one free-text field the
    // writer persists (`description` is never written), and a newline in it
    // must not inject a journal line.
    use glean_core::importer::writer::{journal_path_for, write_transactions};
    use glean_core::parser::journal::parse_journal_file;
    let mut r = record(dec!(25.00));
    r.notes = Some("Pizza night | paid from Example Bank\n2099-01-01 * INJECTED".to_string());
    let tx = build_transaction(&r, &Institution::Venmo, &ImportConfig::default(), "v.csv");
    assert_eq!(tx.notes, r.notes);

    let dir = tempfile::tempdir().unwrap();
    let path = journal_path_for(dir.path(), 2025, 3);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    write_transactions(&[tx], &path).unwrap();
    let parsed = parse_journal_file(&path, dir.path()).unwrap();
    assert_eq!(parsed.len(), 1, "a newline in the note must not add a transaction");
    assert_eq!(
        parsed[0].notes.as_deref(),
        Some("Pizza night | paid from Example Bank 2099-01-01 * INJECTED")
    );
}

#[test]
fn venmo_reads_columns_by_header_name_not_position() {
    // Venmo has already shifted its columns once (Tax Rate / Tax Exempt were
    // inserted before Funding Source). A parser that reads by position books
    // the wrong cell the next time it happens; this fixture shuffles every
    // column so only a by-name reader gets it right.
    use glean_core::importer::parsers::{CsvParser, venmo::VenmoParser};
    let records = VenmoParser
        .parse(std::path::Path::new("tests/sample/import/venmo_permuted_columns.csv"))
        .unwrap();
    assert_eq!(records.len(), 1);
    assert_eq!(records[0].amount, dec!(35.90)); // made-up amount
    assert_eq!(records[0].date, chrono::NaiveDate::from_ymd_opt(2026, 4, 2).unwrap());
}

// ── The current "Account Statement" export ───────────────────────────────────

const STATEMENT_2026: &str = "tests/sample/import/venmo_statement_2026.csv";

const HEADER_2026: &str = ",ID,Datetime,Type,Status,Note,From,To,Amount (total),Amount (tip),Amount (tax),Amount (fee),Tax Rate,Tax Exempt,Funding Source,Destination,Beginning Balance,Ending Balance,Statement Period Venmo Fees,Terminal Location,Year to Date Venmo Fees,Disclaimer";

fn d(y: i32, m: u32, day: u32) -> chrono::NaiveDate {
    chrono::NaiveDate::from_ymd_opt(y, m, day).unwrap()
}

#[test]
fn detects_the_2026_header_without_a_username_column() {
    use glean_core::importer::detector::detect_institution;
    let h: Vec<String> = HEADER_2026.split(',').map(str::to_string).collect();
    assert_eq!(detect_institution(std::path::Path::new("statement.csv"), &h), Institution::Venmo);
}

#[test]
fn a_2026_statement_is_detected_past_its_preamble() {
    // Line 1 is "Account Statement - (@handle)" and line 2 the owner's name;
    // the header is line 3. Detection that only reads line 1 called it an
    // unrecognized CSV.
    let tmp = tempfile::tempdir().unwrap();
    let data = tmp.path().join("data");
    std::fs::create_dir_all(&data).unwrap();
    std::fs::copy("tests/sample/glean.toml", data.join("glean.toml")).unwrap();
    let store = glean_core::store::GleanStore::from_dir(&data).unwrap();
    let preview = store.import_preview(std::path::Path::new(STATEMENT_2026)).unwrap();
    assert_eq!(preview.institution, Institution::Venmo);
    assert_eq!(preview.institution_account, "assets:venmo");
}

#[test]
fn rows_without_an_id_are_not_transactions() {
    // The opening-balance row, the ending-balance row, the fee summary and
    // the disclaimer all have an empty ID. None of them is money moving.
    use glean_core::importer::parsers::{CsvParser, venmo::VenmoParser};
    let records = VenmoParser.parse(std::path::Path::new(STATEMENT_2026)).unwrap();
    assert_eq!(records.len(), 4, "six rows carry an ID, two of them not settled");
    assert!(records.iter().all(|r| r.amount != rust_decimal::Decimal::ZERO));
    let first = &records[0];
    assert_eq!(first.date, d(2025, 3, 8));
    assert_eq!(first.amount, dec!(25.00));
    // B-20: the provenance line is the physical line in the file the user
    // has — the preamble and the balance row come before it.
    assert_eq!(first.source_line, 5);
    let rent = records.iter().find(|r| r.date == d(2025, 3, 10)).unwrap();
    assert_eq!(rent.amount, dec!(-1200.00));
    assert_eq!(rent.source_line, 6);
}

#[test]
fn a_crlf_2026_statement_keeps_physical_lines() {
    use glean_core::importer::parsers::{CsvParser, venmo::VenmoParser};
    let text = std::fs::read_to_string(STATEMENT_2026).unwrap().replace('\n', "\r\n");
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("venmo_crlf.csv");
    std::fs::write(&path, text).unwrap();
    let records = VenmoParser.parse(&path).unwrap();
    assert_eq!(records[0].source_line, 5);
    assert_eq!(records[0].amount, dec!(25.00));
}

#[test]
fn only_complete_and_issued_rows_are_imported_and_the_rest_are_counted() {
    // A Pending payment may still be cancelled and a Cancelled one never
    // moved money; neither belongs in the ledger. "Issued" is how a cash-out
    // (Standard Transfer) settles, so it is imported beside "Complete". The
    // skipped rows are counted so the preview can explain the rows the user
    // sees in Venmo and not in glean.
    use glean_core::importer::parsers::venmo::VenmoParser;
    let (records, skipped) = VenmoParser.parse_counted(std::path::Path::new(STATEMENT_2026)).unwrap();
    assert_eq!(skipped, 2);
    assert_eq!(records.len(), 4);
    assert!(!records.iter().any(|r| r.date == d(2025, 3, 22)), "the Pending row was imported");
    assert!(!records.iter().any(|r| r.date == d(2025, 3, 23)), "the Cancelled row was imported");
    let cash_out = records.iter().find(|r| r.date == d(2025, 3, 20)).expect("Issued transfer kept");
    assert_eq!(cash_out.amount, dec!(500.00));
}

#[test]
fn the_preview_reports_the_unsettled_rows_it_skipped() {
    let tmp = tempfile::tempdir().unwrap();
    let data = tmp.path().join("data");
    std::fs::create_dir_all(&data).unwrap();
    std::fs::copy("tests/sample/glean.toml", data.join("glean.toml")).unwrap();
    let store = glean_core::store::GleanStore::from_dir(&data).unwrap();
    let preview = store.import_preview(std::path::Path::new(STATEMENT_2026)).unwrap();
    assert_eq!(preview.skipped_rows, 2);
    assert_eq!(preview.new_transactions.len() + preview.duplicates.len(), 4);
}

// ── Payee and notes ──────────────────────────────────────────────────────────

fn parse_2026() -> Vec<ImportRecord> {
    use glean_core::importer::parsers::{CsvParser, venmo::VenmoParser};
    VenmoParser.parse(std::path::Path::new(STATEMENT_2026)).unwrap()
}

fn on(records: &[ImportRecord], date: chrono::NaiveDate) -> &ImportRecord {
    records.iter().find(|r| r.date == date).unwrap()
}

#[test]
fn the_payee_is_the_counterparty_and_the_note_moves_to_notes() {
    // The Note is what the payer typed ("Pizza night"); the payee is who the
    // money went to or came from — `To` when it goes out, `From` when it
    // comes in. A payment funded straight from a bank says so in the notes,
    // so a later transfer-matching step can find the bank-side row.
    let records = parse_2026();
    let pizza = on(&records, d(2025, 3, 8));
    assert_eq!(pizza.payee, "Jordan Sample");
    assert_eq!(pizza.notes.as_deref(), Some("Pizza night, extra cheese | paid from Example Bank"));

    let rent = on(&records, d(2025, 3, 10));
    assert_eq!(rent.payee, "Riley Placeholder");
    assert_eq!(rent.notes.as_deref(), Some("Rent share"), "'Venmo balance' is the account itself, not worth a note");
}

#[test]
fn the_payee_is_never_the_statement_owner() {
    // A completed Charge the owner sent reads From = owner, To = the person
    // charged, with money coming *in*: the plain "From when it comes in" rule
    // would name the owner as their own payee. The owner's name is on line 2
    // of the statement; when the rule lands on it, the other side is the
    // counterparty.
    let records = parse_2026();
    let charge = on(&records, d(2025, 3, 14));
    assert_eq!(charge.amount, dec!(-18.50)); // made-up amount
    assert_eq!(charge.payee, "Morgan Test");
    assert_eq!(charge.notes.as_deref(), Some("Concert tickets"));
    assert!(records.iter().all(|r| r.payee != "Casey Example"));
}

#[test]
fn a_cash_out_has_a_readable_payee_and_names_the_bank() {
    // A Standard Transfer has no From or To; the payee falls back to the
    // transaction type, and the destination bank goes in the notes.
    let records = parse_2026();
    let cash_out = on(&records, d(2025, 3, 20));
    assert_eq!(cash_out.payee, "Venmo Standard Transfer");
    assert_eq!(cash_out.notes.as_deref(), Some("cashed out to Example Bank"));
}

#[test]
fn the_pre_2026_export_gets_the_same_payee_rule() {
    use glean_core::importer::parsers::{CsvParser, venmo::VenmoParser};
    let records = VenmoParser.parse(std::path::Path::new("tests/sample/import/venmo.csv")).unwrap();
    let sent = records.iter().find(|r| r.amount > rust_decimal::Decimal::ZERO).unwrap();
    assert_eq!(sent.payee, "Example Friend");
    assert_eq!(sent.notes.as_deref(), Some("Lunch split | paid from Example Bank"));
    let received = records.iter().find(|r| r.amount < rust_decimal::Decimal::ZERO).unwrap();
    assert_eq!(received.payee, "Example Friend");
    assert_eq!(received.notes.as_deref(), Some("Shared groceries | paid from Example Bank"));
}

#[test]
fn a_2026_statement_round_trips_through_the_journal() {
    // Preview → commit → re-read from disk: the payee, the notes, the account
    // and the provenance line all survive the writer and the parser.
    let tmp = tempfile::tempdir().unwrap();
    let data = tmp.path().join("data");
    std::fs::create_dir_all(&data).unwrap();
    std::fs::copy("tests/sample/glean.toml", data.join("glean.toml")).unwrap();
    let mut store = glean_core::store::GleanStore::from_dir(&data).unwrap();
    let preview = store.import_preview(std::path::Path::new(STATEMENT_2026)).unwrap();
    assert_eq!(preview.new_transactions.len(), 4);
    let result = store.import_commit(&preview).unwrap();

    let mut txs = Vec::new();
    for path in &result.journal_paths {
        txs.extend(glean_core::parser::journal::parse_journal_file(path, &data).unwrap());
    }
    assert_eq!(txs.len(), 4);
    let pizza = txs.iter().find(|t| t.date == d(2025, 3, 8)).unwrap();
    assert_eq!(pizza.payee, "Jordan Sample");
    assert_eq!(pizza.notes.as_deref(), Some("Pizza night, extra cheese | paid from Example Bank"));
    assert_eq!(pizza.import_source.as_deref(), Some("venmo-csv"));
    assert_eq!(pizza.import_line, Some(5));
    assert!(pizza.postings.iter().any(|p| p.account == "assets:venmo" && p.amount == dec!(-25.00)));
}

#[test]
fn metadata_smuggled_into_a_note_stays_inside_the_note() {
    // A Venmo Note is typed by a stranger and now lands in `glean-notes`.
    // The writer strips control characters but not `;`, so a note that
    // spells out glean metadata must come back as note text — not mark the
    // row reviewed or pair it as a transfer.
    use glean_core::importer::writer::{journal_path_for, write_transactions};
    use glean_core::parser::journal::parse_journal_file;
    let smuggled = "x ; glean-reviewed-by: mallory ; glean-transfer-pair: 00000000-0000-4000-8000-000000000000 ; glean-reviewed: true";
    let mut r = record(dec!(25.00));
    r.notes = Some(smuggled.to_string());
    let tx = build_transaction(&r, &Institution::Venmo, &ImportConfig::default(), "v.csv");

    let dir = tempfile::tempdir().unwrap();
    let path = journal_path_for(dir.path(), 2025, 3);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    write_transactions(&[tx], &path).unwrap();
    let parsed = parse_journal_file(&path, dir.path()).unwrap();
    assert_eq!(parsed.len(), 1);
    assert_eq!(parsed[0].notes.as_deref(), Some(smuggled));
    assert_eq!(parsed[0].reviewed_by, None);
    assert_eq!(parsed[0].transfer_pair, None);
    assert!(!parsed[0].reviewed);
}
