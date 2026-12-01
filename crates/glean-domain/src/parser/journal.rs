use crate::{
    error::Result,
    models::transaction::Transaction,
    parser::cst::{self, JournalItem},
};
use std::path::Path;

pub use cst::split_first_token;

/// The portable relative path key used to derive deterministic IDs for
/// hand-written transactions without `; glean-id:`. Always `/`-separated
/// across platforms so a synced directory yields identical UUIDs everywhere.
pub fn derived_id_key(path: &Path, journal_dir: &Path) -> String {
    match path.strip_prefix(journal_dir) {
        Ok(rel) => rel
            .components()
            .map(|c| c.as_os_str().to_string_lossy())
            .collect::<Vec<_>>()
            .join("/"),
        Err(_) => path.to_string_lossy().to_string(),
    }
}

/// Parse journal text into transactions via the canonical lossless CST.
pub fn parse_journal_str(content: &str, source_file: &str, id_key: &str) -> Result<Vec<Transaction>> {
    Ok(parse_journal_str_with_tx_tags(content, source_file, id_key)?
        .into_iter()
        .map(|(t, _)| t)
        .collect())
}

/// [`parse_journal_str`] with each transaction's transaction-level spreading tags.
pub fn parse_journal_str_with_tx_tags(
    content: &str,
    source_file: &str,
    id_key: &str,
) -> Result<Vec<(Transaction, Vec<String>)>> {
    let doc = cst::parse_document(content, source_file, id_key)?;
    let mut out = Vec::new();
    for item in doc.items {
        if let JournalItem::Transaction(tx) = item {
            out.push((tx.transaction, tx.tx_tags));
        }
    }
    Ok(out)
}
