//! CSV export of transactions, shared so every surface (GUI/CLI) exports
//! identically and safely.

use crate::models::transaction::Transaction;

/// Prefix a leading spreadsheet-formula trigger with an apostrophe (OWASP CSV
/// injection guidance) so a counterparty-controlled text field can't execute as
/// a formula when the export is opened in Excel/Sheets. Applied only to the
/// free-text columns — the numeric/typed columns (date, amount, id) are
/// app-generated and left untouched so amounts stay numeric.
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
    wtr.write_record(["Date", "Payee", "Amount", "Account", "Currency", "Tags", "ID"])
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
            ])
            .expect("write row");
        }
    }
    String::from_utf8(wtr.into_inner().expect("flush csv")).expect("utf8 csv")
}
