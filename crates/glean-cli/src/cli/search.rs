use super::filter::Filter;
use anyhow::{Context, Result};
use glean_core::store::GleanStore;
use rust_decimal::Decimal;
use std::path::Path;

/// `glean search [QUERY]` — the transactions the shared filter selects
/// (`--tag`, `--account`, `--payee`, the period — docs § Filtering), narrowed
/// by search's own criteria:
///
/// - `QUERY` — free text matched against payee / note / account / amount / tag at
///   once, the same predicate the GUI and TUI filter boxes use. It is a
///   search-only convenience; the structured flags are the shared ones.
/// - `--amount` — an exact amount on any posting, sign ignored.
pub fn run(
    journal_dir: &Path,
    query: Option<&str>,
    amount: Option<Decimal>,
    filter: &Filter,
    json: bool,
) -> Result<()> {
    let store = GleanStore::from_dir(journal_dir)
        .with_context(|| format!("Failed to open: {}", journal_dir.display()))?;
    let all = store.transactions_in_scope(&filter.scope())?;
    let hits: Vec<&_> = all
        .iter()
        .filter(|tx| query.is_none_or(|q| tx.matches_query(q)))
        .filter(|tx| amount.is_none_or(|a| tx.postings.iter().any(|p| p.amount.abs() == a.abs())))
        .collect();

    if json {
        println!("{}", serde_json::to_string_pretty(&hits)?);
        return Ok(());
    }

    let what = match query {
        Some(q) => format!("matching {q:?}"),
        None => "in this filter".to_string(),
    };
    if hits.is_empty() {
        match query {
            Some(q) => println!("No transactions match {q:?}."),
            None => println!("No transactions {what}."),
        }
        return Ok(());
    }

    println!("{} transaction(s) {what} — money in +, money out −; * reviewed, ! pending:\n", hits.len());
    for tx in &hits {
        // The amount from the household's side (glean_core::household), as
        // `glean import` prints it — not the category leg's sign, which made
        // a charge read positive and a refund negative.
        let household = tx.household();
        let cat = tx.postings.iter()
            .find(|p| p.account.starts_with("expenses:") || p.account.starts_with("income:"));
        let account = match (cat, &household.from, &household.to) {
            (Some(p), _, _) => p.account.clone(),
            (None, Some(f), Some(t)) => format!("{f} → {t}"),
            _ => tx.postings.first().map(|p| p.account.clone()).unwrap_or_else(|| "—".into()),
        };
        let amount  = household.plain();
        let flag    = if tx.reviewed { '*' } else { '!' };
        let source  = tx.import_source.as_deref().unwrap_or("");
        println!("{flag} {}  {:<34}  {:>16}  {}  [{source}]",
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
