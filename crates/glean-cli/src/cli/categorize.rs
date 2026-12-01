use super::filter::Filter;
use anyhow::{Context, Result};
use glean_core::store::GleanStore;
use std::path::Path;
use uuid::Uuid;

/// `glean categorize <query> <account>` — recategorize the single category leg
/// of every PENDING (`!`) transaction matching `query` to `account`, and mark
/// them reviewed. Same match predicate as `search` (payee / note / account /
/// amount / tag, case-insensitive substring).
///
/// Only pending transactions are touched, so this never clobbers a transaction
/// you've already reviewed or categorized by hand. Splits (more than one
/// category leg) are skipped and reported, never silently collapsed.
pub fn run(
    journal_dir: &Path,
    query: &str,
    account: &str,
    filter: &Filter,
) -> Result<()> {
    let mut store = GleanStore::from_dir(journal_dir)
        .with_context(|| format!("Failed to open: {}", journal_dir.display()))?;

    // The shared filter (docs § Filtering) narrows the set; QUERY then picks.
    let all = store.transactions_in_scope(&filter.scope())?;
    let ids: Vec<Uuid> = all
        .iter()
        .filter(|tx| !tx.reviewed && tx.matches_query(query))
        .map(|tx| tx.id)
        .collect();

    if ids.is_empty() {
        println!("No pending transactions match {query:?}.");
        return Ok(());
    }

    let summary = store.recategorize_many(&ids, account)?;
    print!("Categorized {} transaction(s) → {account}", summary.recategorized);
    if summary.skipped_splits > 0 {
        print!(
            " (skipped {} split{} — recategorize those individually)",
            summary.skipped_splits,
            if summary.skipped_splits == 1 { "" } else { "s" }
        );
    }
    println!(".");
    Ok(())
}
