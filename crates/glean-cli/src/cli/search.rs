use anyhow::{Context, Result};
use glean_core::store::GleanStore;
use std::path::Path;

/// `glean search <query>` — list transactions matching a query, using the same
/// predicate (payee / account / amount / tag, case-insensitive) the GUI and
/// TUI use, so all three surfaces filter identically.
pub fn run(journal_dir: &Path, query: &str, year: Option<i32>, month: Option<u32>) -> Result<()> {
    let store = GleanStore::from_dir(journal_dir)
        .with_context(|| format!("Failed to open: {}", journal_dir.display()))?;
    let all = store.export_transactions(year, month)?;
    let hits: Vec<&_> = all.iter().filter(|tx| tx.matches_query(query)).collect();

    if hits.is_empty() {
        println!("No transactions match {query:?}.");
        return Ok(());
    }

    println!("{} transaction(s) matching {query:?}:\n", hits.len());
    for tx in &hits {
        let cat = tx.postings.iter()
            .find(|p| p.account.starts_with("expenses:") || p.account.starts_with("income:"))
            .or_else(|| tx.postings.first());
        let account = cat.map(|p| p.account.as_str()).unwrap_or("—");
        let amount  = cat.map(|p| p.amount.to_string()).unwrap_or_default();
        let flag    = if tx.reviewed { '*' } else { '!' };
        let source  = tx.import_source.as_deref().unwrap_or("");
        println!("{flag} {}  {:<34}  {:>12}  {}  [{source}]",
            tx.date, ellipsize(&tx.payee, 34), amount, account);
    }
    Ok(())
}

fn ellipsize(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        let mut out: String = s.chars().take(max.saturating_sub(1)).collect();
        out.push('…');
        out
    }
}
