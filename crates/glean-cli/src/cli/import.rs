use anyhow::{Context, Result};
use glean_core::store::GleanStore;
use std::{
    io::{self, Write},
    path::Path,
};

pub fn run(journal_dir: &Path, csv_path: &Path, yes: bool) -> Result<()> {
    let mut store = GleanStore::from_dir(journal_dir)
        .with_context(|| format!("Failed to open journal directory: {}", journal_dir.display()))?;

    println!("Scanning {}...", csv_path.display());

    let preview = store.import_preview(csv_path)
        .with_context(|| format!("Failed to preview import: {}", csv_path.display()))?;

    println!();
    println!("Institution:  {}", preview.institution.slug());
    println!("New:          {} transaction(s)", preview.new_transactions.len());
    println!("Duplicates:   {} skipped", preview.duplicates.len());
    println!("Journal:      {}", preview.journal_path.display());
    println!("Statement →   {}", preview.statement_dest.display());

    if preview.new_transactions.is_empty() {
        println!("\nNothing new to import.");
        return Ok(());
    }

    println!();
    println!("{:<12}  {:>10}  Payee", "Date", "Amount");
    println!("{}", "─".repeat(60));
    for tx in &preview.new_transactions {
        // Show the first non-institution posting amount (expenses/income) as the display amount
        let amount = tx.postings.iter()
            .find(|p| p.account.starts_with("expenses:") || p.account.starts_with("income:"))
            .map(|p| p.amount)
            .unwrap_or_default();
        println!("{:<12}  {:>10}  {}", tx.date, amount, tx.payee);
    }

    if !yes {
        println!();
        print!("Import {} transaction(s)? [y/N] ", preview.new_transactions.len());
        io::stdout().flush()?;
        let mut input = String::new();
        io::stdin().read_line(&mut input)?;
        if !input.trim().eq_ignore_ascii_case("y") {
            println!("Aborted.");
            return Ok(());
        }
    }

    let result = store.import_commit(&preview)
        .context("Failed to commit import")?;

    println!();
    println!("Imported {} transaction(s) → {}", result.imported_count, result.journal_path.display());
    println!("Statement saved → {}", result.statement_path.display());

    Ok(())
}
