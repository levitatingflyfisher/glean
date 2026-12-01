//! Persona run 2026-10 (S-2): a card return imported into
//! `income:uncategorized`, so a trip's refund did not net against its
//! charge — the trip cost $1,488.40 with "income $150" beside it instead of // made-up amount
//! $1,338.40. An inflow on a credit-card (liability) account that is not a
//! payment now books as a negative `expenses:uncategorized` (the refund
//! convention); payments, and every inflow on an asset account, are unchanged.

use glean_core::importer::builder::build_transaction;
use glean_core::importer::detector::Institution;
use glean_core::importer::record::ImportRecord;
use glean_core::models::config::{CategorizationRule, ImportConfig};
use glean_core::store::{GleanStore, Scope};
use rust_decimal::Decimal;
use rust_decimal_macros::dec;

fn record(payee: &str, amount: Decimal) -> ImportRecord {
    ImportRecord {
        date: chrono::NaiveDate::from_ymd_opt(2026, 7, 12).unwrap(),
        payee: payee.to_string(),
        amount,
        raw_row: 2,
        source_line: 2,
        notes: None,
    }
}

fn legs(payee: &str, amount: Decimal, inst: Institution) -> Vec<(String, Decimal)> {
    build_transaction(&record(payee, amount), &inst, &ImportConfig::default(), "s.csv")
        .postings
        .into_iter()
        .map(|p| (p.account, p.amount))
        .collect()
}

#[test]
fn a_card_return_books_as_a_negative_expense() {
    for inst in [Institution::Amex, Institution::ChaseSapphire, Institution::Citi, Institution::Discover] {
        let l = legs("HOTEL ALPINA RETURN", dec!(-150.00), inst.clone());
        assert!(l.contains(&("expenses:uncategorized".into(), dec!(-150.00))), "{inst:?}: {l:?}");
        assert!(l.iter().any(|(a, amt)| a.starts_with("liabilities:") && *amt == dec!(150.00)), "{l:?}");
        assert!(!l.iter().any(|(a, _)| a.starts_with("income:")), "{l:?}");
    }
}

#[test]
fn a_card_payment_still_books_to_income_uncategorized() {
    // Real payment descriptions from the fixtures and statements: these are
    // money moved from checking, not refunds, and must stay where pairing,
    // rules and Review have always found them.
    for payee in [
        "AUTOPAY PAYMENT", "PAYMENT THANK YOU", "AUTOPAY AUTO-PMT", "INTERNET PAYMENT",
        "ONLINE PAYMENT - THANK YOU", "MOBILE PYMT", "Payment",
        "DIRECT DEBIT AMEX EPAYMENT ACH PMT",
    ] {
        let l = legs(payee, dec!(-500.00), Institution::Amex);
        assert!(l.contains(&("income:uncategorized".into(), dec!(-500.00))), "{payee}: {l:?}");
    }
}

#[test]
fn inflows_on_asset_accounts_are_unchanged() {
    let l = legs("PAYROLL DIRECT DEPOSIT", dec!(-5000.00), Institution::ChaseChecking);
    assert!(l.contains(&("income:uncategorized".into(), dec!(-5000.00))), "{l:?}");
    let l = legs("AMAZON REFUND", dec!(-37.46), Institution::Privacy); // made-up amount
    assert!(l.contains(&("income:uncategorized".into(), dec!(-37.46))), "assets account: unchanged: {l:?}"); // made-up amount
}

#[test]
fn a_refund_and_a_payment_are_both_inflows_to_a_direction_rule() {
    use glean_core::importer::categorizer::apply_rules;
    let mut refund = build_transaction(&record("HOTEL ALPINA", dec!(-150.00)), &Institution::Amex, &ImportConfig::default(), "s.csv");
    let mut charge = build_transaction(&record("HOTEL ALPINA", dec!(412.00)), &Institution::Amex, &ImportConfig::default(), "s.csv"); // made-up amount
    let inflow_rule = CategorizationRule {
        payee_contains: Some("HOTEL".into()),
        payee_regex: None,
        account: "expenses:travel:lodging".into(),
        direction: Some("inflow".into()),
    };
    apply_rules(std::slice::from_mut(&mut refund), std::slice::from_ref(&inflow_rule));
    apply_rules(std::slice::from_mut(&mut charge), &[inflow_rule]);
    assert!(refund.postings.iter().any(|p| p.account == "expenses:travel:lodging"),
        "an inflow rule still matches a card refund: {:?}", refund.postings);
    assert!(charge.postings.iter().any(|p| p.account == "expenses:uncategorized"),
        "an inflow rule does not match a charge: {:?}", charge.postings);
}

fn data_dir(tmp: &std::path::Path) -> std::path::PathBuf {
    let dir = tmp.join("h");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("glean.toml"), "[sync]\njournal_dir = \".\"\ncache_path = \":memory:\"\n").unwrap();
    dir
}

const TRIP_CSV: &str = "\
Date,Description,Card Member,Account #,Amount
07/10/2026,HOTEL ALPINA,RUTH,-XXXXX1234,410.00
07/12/2026,HOTEL ALPINA,RUTH,-XXXXX1234,-150.00
07/14/2026,AUTOPAY PAYMENT,RUTH,-XXXXX1234,-260.00
";

#[test]
fn an_imported_refund_nets_against_the_charge_and_the_payment_does_not() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = data_dir(tmp.path());
    let csv = tmp.path().join("amex.csv");
    std::fs::write(&csv, TRIP_CSV).unwrap();
    let mut store = GleanStore::from_dir(&dir).unwrap();
    let preview = store.import_preview(&csv).unwrap();
    store.import_commit(&preview).unwrap();

    let hotel = Scope { payee_contains: Some("ALPINA".into()), ..Scope::default() };
    let t = store.scope_totals(&hotel).unwrap();
    assert_eq!(t.expenses, dec!(260.00), "410 charged, 150 refunded: 260 net"); // made-up amount
    assert_eq!(t.income, Decimal::ZERO, "a refund is not income");

    let all = store.scope_totals(&Scope::default()).unwrap();
    assert_eq!(all.income, dec!(260.00), "the payment still lands in income:uncategorized, as before"); // made-up amount
}

#[test]
fn reimporting_over_a_journal_written_before_the_change_still_dedups() {
    // The refund as glean wrote it before this change: income:uncategorized.
    let tmp = tempfile::tempdir().unwrap();
    let dir = data_dir(tmp.path());
    std::fs::create_dir_all(dir.join("2026")).unwrap();
    std::fs::write(dir.join("2026/07-july.journal"), "\
2026-07-12 ! HOTEL ALPINA
    ; glean-id: 00000000-0000-4000-a000-000000000777
    ; glean-import-source: amex-csv
    liabilities:credit:amex            $150.00
    income:uncategorized              -$150.00
").unwrap();
    let csv = tmp.path().join("amex.csv");
    std::fs::write(&csv, TRIP_CSV).unwrap();
    let store = GleanStore::from_dir(&dir).unwrap();
    let preview = store.import_preview(&csv).unwrap();
    assert_eq!(preview.duplicates.len(), 1, "the old-shape refund is the same statement row");
    assert_eq!(preview.new_transactions.len(), 2, "the charge and the payment are new");
}
