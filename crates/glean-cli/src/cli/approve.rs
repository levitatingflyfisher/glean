//! `glean approve <ID>…` — mark named pending transactions reviewed without
//! touching any posting.
//!
//! `categorize` and `recategorize` approve as a side effect of moving a
//! category, so they cannot help with a transfer, a split or an equity-only
//! entry (no single category to move), and `review` is terminal-only. Naming
//! the ids is the consent, as with `void <ID>`. Every id is checked before
//! anything is written, the write is one all-or-nothing pass through the
//! undo log (`GleanStore::mark_reviewed_many`), and each transaction prints a
//! line.

use anyhow::{bail, Result};
use glean_core::store::{GleanStore, ReviewItem};
use std::path::Path;
use uuid::Uuid;

pub fn run(dir: &Path, ids: &[Uuid]) -> Result<()> {
    let mut store = GleanStore::from_dir(dir)?;
    let all = store.export_transactions(None, None)?;

    let mut seen = std::collections::HashSet::new();
    let mut found = Vec::new();
    for id in ids.iter().filter(|id| seen.insert(**id)) {
        let Some(tx) = all.iter().find(|t| t.id == *id) else {
            bail!("transaction {id} not found — nothing was changed; find ids with `glean search`");
        };
        found.push(tx);
    }

    let items: Vec<ReviewItem> = found.iter()
        .filter(|t| !t.reviewed)
        .map(|t| ReviewItem { tx_id: t.id, tags: Vec::new() })
        .collect();
    if !items.is_empty() {
        store.mark_reviewed_many(&items)?;
    }

    for tx in &found {
        if tx.reviewed {
            println!("{} {}: already reviewed", tx.date, tx.payee);
        } else {
            println!("{} {}: approved", tx.date, tx.payee);
        }
    }
    let n = items.len();
    println!("Approved {n} transaction(s)");
    if n > 0 {
        println!("Undo: glean undo");
    }
    Ok(())
}
