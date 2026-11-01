use anyhow::{Context, Result};
use glean_core::store::GleanStore;
use std::path::Path;

/// Import scraped Amazon orders into the `.glean/amazon_orders.jsonl` sidecar.
/// The orders then surface item titles on matching Amazon charges in Review.
pub fn run_import(journal_dir: &Path, csv_path: &Path) -> Result<()> {
    let mut store = GleanStore::from_dir(journal_dir)
        .with_context(|| format!("Failed to open journal directory: {}", journal_dir.display()))?;

    let count = store.import_amazon_orders(csv_path)
        .with_context(|| format!("Failed to import Amazon orders from {}", csv_path.display()))?;

    println!("Imported {count} Amazon order(s) into the sidecar.");
    println!("Open Review to see item titles matched onto your Amazon charges.");
    Ok(())
}
