//! `glean recategorize <ID>… --to <ACCOUNT>` — move named transactions to a
//! category whether or not they are reviewed.
//!
//! `categorize` works on pending matches of a query; this is the by-id form the
//! GUI's Transactions screen already had. Naming the ids is the consent (as with
//! `void <ID>`), so it never prompts. The batch is all-or-nothing
//! (`GleanStore::recategorize_many`), each moved transaction is marked reviewed
//! (categorizing is deciding, as in `categorize`), and each
//! move prints its old category; `glean undo` takes the whole batch back.

use anyhow::{bail, Result};
use glean_core::store::GleanStore;
use std::path::Path;
use uuid::Uuid;

pub fn run(dir: &Path, ids: &[Uuid], to: &str) -> Result<()> {
    let mut store = GleanStore::from_dir(dir)?;
    let all = store.export_transactions(None, None)?;

    // Check every id before writing anything.
    let mut moves = Vec::new();
    for id in ids {
        let Some(tx) = all.iter().find(|t| t.id == *id) else {
            bail!("transaction {id} not found — nothing was changed; find ids with `glean search`");
        };
        let legs: Vec<&str> = tx.postings.iter()
            .map(|p| p.account.as_str())
            .filter(|a| a.starts_with("expenses:") || a.starts_with("income:"))
            .collect();
        moves.push((tx, legs));
    }

    let summary = store.recategorize_many(ids, to)?;

    let mut approved = 0usize;
    for (tx, legs) in &moves {
        match legs.as_slice() {
            [old] if *old == to && tx.reviewed => eprintln!("{} {}: already {to} and reviewed", tx.date, tx.payee),
            [old] if *old == to => {
                approved += 1;
                eprintln!("{} {}: already {to}, approved", tx.date, tx.payee);
            }
            [old] => eprintln!("{} {}: {old} → {to}", tx.date, tx.payee),
            [] => eprintln!("{} {}: no category posting, left alone — `glean approve {}` marks it reviewed", tx.date, tx.payee, tx.id),
            _ => eprintln!(
                "{} {}: split across {} categories, left alone — edit it in the GUI, or `glean approve {}` to mark it reviewed",
                tx.date, tx.payee, legs.len(), tx.id
            ),
        }
    }
    if summary.recategorized > 0 || approved == 0 {
        println!("Recategorized {} transaction(s) → {to}", summary.recategorized);
    }
    if approved > 0 {
        println!("Approved {approved} already in {to}");
    }
    if summary.recategorized > 0 || approved > 0 {
        eprintln!("Undo: glean undo");
    }
    Ok(())
}
