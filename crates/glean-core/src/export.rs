//! CSV export of transactions, shared so every surface (GUI/CLI) exports
//! identically and safely.

use crate::models::transaction::Transaction;

/// Prefix a leading spreadsheet-formula trigger with an apostrophe (OWASP CSV
/// injection guidance) so a counterparty-controlled text field can't execute as
/// a formula when the export is opened in Excel/Sheets. Applied only to the
/// free-text columns and the boolean one — the numeric/opaque columns (date,
/// amount, id) are app-generated and left untouched so amounts stay numeric.
fn neutralize(s: &str) -> String {
    match s.chars().next() {
        Some('=') | Some('+') | Some('-') | Some('@') | Some('\t') | Some('\r') => {
            format!("'{s}")
        }
        _ => s.to_string(),
    }
}

/// Render transactions (one row per posting) as RFC-4180 CSV via `csv::Writer`,
/// so a comma or quote in ANY field (not just the payee) is quoted rather than
/// splitting the row, and the free-text fields are neutralized against formula
/// injection.
pub fn transactions_to_csv(txns: &[Transaction]) -> String {
    let mut wtr = csv::Writer::from_writer(Vec::new());
    // `Reviewed` came last so every column that existed before kept its index
    // for anything reading by position (report `A:A-EXPORT-1`); `Money in/out`
    // is appended after it for the same reason.
    //
    // `Amount` is the posting's double-entry amount, exactly as the journal
    // holds it (hledger-compatible: a paycheck's income leg is negative).
    // `Money in/out` is the household side (`crate::household`): filled on the
    // balance-sheet legs only (assets/liabilities), blank on category legs, so
    // summing the column gives the net change to what the household owns — a
    // paycheck +5000, a grocery -127.43, a card refund +150, and a card
    // payment from checking -500 and +500 on its two legs (net zero: a
    // transfer).
    wtr.write_record([
        "Date", "Payee", "Amount", "Account", "Currency", "Tags", "ID", "Reviewed", "Money in/out",
    ])
    .expect("write header");
    for tx in txns {
        for posting in &tx.postings {
            wtr.write_record([
                tx.date.to_string(),
                neutralize(&tx.payee),
                posting.amount.to_string(),
                neutralize(&posting.account),
                neutralize(&posting.currency),
                neutralize(&posting.tags.join(";")),
                tx.id.to_string(),
                // Rendered `true`/`false` — the `Display` the CLI's own writer
                // used before this became the one writer. Neutralized like
                // every other cell for uniformity; the two literals it can hold
                // are never formula triggers, so it is a no-op in practice.
                neutralize(&tx.reviewed.to_string()),
                if crate::household::is_balance_sheet(&posting.account) {
                    posting.amount.to_string()
                } else {
                    String::new()
                },
            ])
            .expect("write row");
        }
    }
    String::from_utf8(wtr.into_inner().expect("flush csv")).expect("utf8 csv")
}
