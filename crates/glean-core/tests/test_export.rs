use chrono::NaiveDate;
use glean_core::export::transactions_to_csv;
use glean_core::models::transaction::{Posting, Transaction};
use rust_decimal_macros::dec;
use uuid::Uuid;

fn tx(payee: &str, account: &str) -> Transaction {
    Transaction {
        id: Uuid::nil(),
        date: NaiveDate::from_ymd_opt(2026, 1, 5).unwrap(),
        payee: payee.to_string(),
        description: None,
        reviewed: false,
        reviewed_by: None,
        transfer_pair: None,
        reimburses: None,
        import_source: None,
        import_file: None,
        import_line: None,
        auto_categorized: false,
        notes: None,
        journal_file: String::new(),
        journal_line: 0,
        postings: vec![Posting {
            account: account.to_string(),
            amount: dec!(50.00),
            currency: "USD".to_string(),
            tags: vec![],
        }],
    }
}

#[test]
fn neutralizes_formula_injection_in_payee() {
    let csv = transactions_to_csv(&[tx("=HYPERLINK(\"http://evil\",1)", "expenses:food")]);
    assert!(
        csv.contains("'=HYPERLINK"),
        "a leading = in the payee must be apostrophe-prefixed; got:\n{csv}"
    );
}

#[test]
fn account_with_comma_is_quoted_not_split() {
    let csv = transactions_to_csv(&[tx("Groceries", "assets:brok,LLC")]);
    assert!(
        csv.contains("\"assets:brok,LLC\""),
        "a comma in the account must be quoted, not split the row; got:\n{csv}"
    );
}

#[test]
fn amount_is_left_numeric_not_neutralized() {
    // A negative amount must stay a number (not become '-50.00 text).
    let mut t = tx("Groceries", "expenses:food");
    t.postings[0].amount = dec!(-50.00);
    let csv = transactions_to_csv(&[t]);
    assert!(csv.contains("-50.00") && !csv.contains("'-50.00"), "got:\n{csv}");
}
