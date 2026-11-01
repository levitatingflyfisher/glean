use anyhow::{Context, Result};
use chrono::NaiveDate;
use glean_core::store::GleanStore;
use rust_decimal::Decimal;
use std::path::Path;

pub fn run(
    journal_dir: &Path,
    date: NaiveDate,
    payee: &str,
    amount: Decimal,
    from_account: &str,
    category: &str,
    note: Option<&str>,
) -> Result<()> {
    let mut store = GleanStore::from_dir(journal_dir)
        .with_context(|| format!("Failed to open: {}", journal_dir.display()))?;
    let id = store.add_transaction(date, payee, amount, from_account, category, note)?;
    println!("Added transaction {id}");
    Ok(())
}
