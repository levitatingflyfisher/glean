use anyhow::{Context, Result};
use glean_core::store::{GleanStore, Transaction};
use std::path::Path;

pub fn run(journal_dir: &Path, year: Option<i32>, month: Option<u32>, format: &str) -> Result<()> {
    let store = GleanStore::from_dir(journal_dir)
        .with_context(|| format!("Failed to open: {}", journal_dir.display()))?;
    let transactions = store.export_transactions(year, month)?;

    match format {
        "json" => {
            println!("{}", serde_json::to_string_pretty(&transactions)?);
        }
        _ => {
            print_csv(&transactions);
        }
    }
    Ok(())
}

fn print_csv(transactions: &[Transaction]) {
    println!("date,payee,account,amount,currency,reviewed");
    for tx in transactions {
        let payee = csv_field(&tx.payee);
        let date  = tx.date.format("%Y-%m-%d");
        for posting in &tx.postings {
            let account  = csv_field(&posting.account);
            let currency = csv_field(&posting.currency);
            println!("{},{},{},{},{},{}",
                date, payee, account, posting.amount, currency, tx.reviewed);
        }
    }
}

fn csv_field(s: &str) -> String {
    if s.contains(',') || s.contains('"') || s.contains('\n') {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
    }
}
