pub use glean_domain::parser::journal::*;

use crate::{error::Result, models::transaction::Transaction};
use std::path::Path;

pub fn parse_journal_file(path: &Path, journal_dir: &Path) -> Result<Vec<Transaction>> {
    Ok(parse_journal_file_with_tx_tags(path, journal_dir)?
        .into_iter()
        .map(|(t, _)| t)
        .collect())
}

/// [`parse_journal_file`], with each transaction's transaction-level spreading
/// tags (`life:`, `resale:`, `salvage:`, `spread:`, `spread-end:`).
pub fn parse_journal_file_with_tx_tags(
    path: &Path,
    journal_dir: &Path,
) -> Result<Vec<(Transaction, Vec<String>)>> {
    let content = std::fs::read_to_string(path)?;
    parse_journal_str_with_tx_tags(
        &content,
        &path.to_string_lossy(),
        &derived_id_key(path, journal_dir),
    )
}
