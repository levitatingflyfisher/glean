use super::filter::Filter;
use anyhow::{Context, Result};
use glean_core::store::GleanStore;
use std::path::Path;

/// `glean export` — every transaction the filter selects (docs § Filtering).
pub fn run(journal_dir: &Path, filter: &Filter, format: &str) -> Result<()> {
    let store = GleanStore::from_dir(journal_dir)
        .with_context(|| format!("Failed to open: {}", journal_dir.display()))?;
    let transactions = store.transactions_in_scope(&filter.scope())?;

    match format {
        "json" => {
            println!("{}", serde_json::to_string_pretty(&transactions)?);
        }
        _ => {
            // Report `A:A-EXPORT-1`. This is the one CSV writer — the one the
            // GUI already uses and ADR-0005 names: RFC-4180 quoting on every
            // field, not just the payee, and `export::neutralize` on the
            // free-text ones so a payee an importer put there cannot execute as
            // a formula in Excel. It terminates its own final record, so the
            // print is `print!`, not `println!`.
            print!("{}", glean_core::export::transactions_to_csv(&transactions));
        }
    }
    Ok(())
}
