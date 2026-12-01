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
        import_batch: None,
        auto_categorized: false,
        notes: None,
        journal_file: String::new(),
        journal_line: 0,
        postings: vec![Posting {
            account: account.to_string(),
            amount: dec!(50.00),
            currency: "USD".to_string(),
            tags: vec![],
            balance_assertion: None,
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

// ── `A:A-EXPORT-1` — the reviewed flag is part of the shared row ─────────────
//
// Routing the CLI's `export --format csv` through this writer (commit 9deac95)
// dropped the `reviewed` column the CLI's own writer had carried, so a script
// reading that export lost the one signal separating a freshly imported row
// from a checked one. `--format json` still had it; CSV, the format people
// actually pipe, did not.
//
// It goes on the *end* so every existing column keeps its index, and it is
// rendered `true`/`false` — the same `Display` the old CLI writer used.

#[test]
fn header_carries_reviewed_as_the_last_column() {
    let csv = transactions_to_csv(&[tx("Groceries", "expenses:food")]);
    assert_eq!(
        csv.lines().next(),
        Some("Date,Payee,Amount,Account,Currency,Tags,ID,Reviewed,Money in/out"),
        "the shared header must carry Reviewed, then Money in/out; got:\n{csv}"
    );
}

#[test]
fn reviewed_flag_is_rendered_true_or_false() {
    let mut unreviewed = tx("Groceries", "expenses:food");
    unreviewed.reviewed = false;
    let csv = transactions_to_csv(&[unreviewed]);
    let row = csv.lines().nth(1).expect("one posting, one row");
    assert!(
        row.ends_with(",false,"),
        "an unreviewed transaction must end the row with false; got:\n{row}"
    );

    let mut reviewed = tx("Groceries", "expenses:food");
    reviewed.reviewed = true;
    let csv = transactions_to_csv(&[reviewed]);
    let row = csv.lines().nth(1).expect("one posting, one row");
    assert!(
        row.ends_with(",true,"),
        "a reviewed transaction must end the row with true; got:\n{row}"
    );
}

/// Every posting of a multi-posting transaction carries the transaction's flag
/// (the row is per-posting, the flag is per-transaction).
#[test]
fn every_posting_row_carries_the_transactions_flag() {
    let mut t = tx("Groceries", "expenses:food");
    t.reviewed = true;
    t.postings.push(Posting {
        account: "assets:checking".to_string(),
        amount: dec!(-50.00),
        currency: "USD".to_string(),
        tags: vec![],
        balance_assertion: None,
    });
    let csv = transactions_to_csv(&[t]);
    let rows: Vec<&str> = csv.lines().skip(1).collect();
    assert_eq!(rows.len(), 2, "one row per posting; got:\n{csv}");
    for row in rows {
        assert!(row.contains(",true,"), "got:\n{row}");
    }
}

// ── Persona run 2026-10, rule 1 — the household-side column ────────────────
//
// `Amount` stays the double-entry posting amount (hledger-compatible). The
// appended `Money in/out` column carries the household side on balance-sheet
// legs only, so it sums to the net change to what the household owns.

fn legs(payee: &str, legs: &[(&str, &str)]) -> Transaction {
    let mut t = tx(payee, "expenses:food");
    t.postings = legs.iter().map(|(a, amt)| glean_core::models::transaction::Posting {
        account: a.to_string(), amount: amt.parse().unwrap(), currency: "USD".into(), tags: vec![],
        balance_assertion: None,
    }).collect();
    t
}

fn money_column(csv: &str) -> Vec<String> {
    let mut r = csv::Reader::from_reader(csv.as_bytes());
    r.records().map(|rec| rec.unwrap().get(8).unwrap().to_string()).collect()
}

#[test]
fn money_in_out_column_reads_from_the_household_side() {
    let csv = transactions_to_csv(&[
        legs("PAYROLL", &[("assets:checking", "5000"), ("income:salary", "-5000")]),
        legs("GROCER", &[("expenses:food", "127.43"), ("assets:checking", "-127.43")]), // made-up amount
        legs("HOTEL REFUND", &[("liabilities:credit:amex", "150"), ("expenses:travel", "-150")]),
        legs("AMEX PAYMENT", &[("liabilities:credit:amex", "500"), ("assets:checking", "-500")]),
    ]);
    assert_eq!(
        money_column(&csv),
        vec!["5000", "", "", "-127.43", "150", "", "500", "-500"], // made-up amount
        "paycheck +5000, grocery -127.43, refund +150, card payment +500/-500 (a transfer nets to zero):\n{csv}" // made-up amount
    );
}
