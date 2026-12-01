//! `glean link-reimbursement --child <ID|QUERY> --parent <ID|QUERY> [FILTER]`
//! — mark the `--child` transaction as reimbursing the `--parent` expense.
//!
//! Each side is an id, or free text matched the way `glean search` matches it
//! (payee / note / account / amount / tag), within the shared filter flags. A query
//! must pick exactly one transaction: one that matches several lists them,
//! with their ids, and links nothing (exit 1) — re-run with the id, a
//! narrower query, or a filter.

use super::filter::Filter;
use anyhow::{bail, Result};
use glean_core::store::{GleanStore, Transaction};
use std::path::Path;
use uuid::Uuid;

pub fn run(dir: &Path, child: &str, parent: &str, filter: &Filter) -> Result<()> {
    let mut store = GleanStore::from_dir(dir)?;
    let scoped = store.transactions_in_scope(&filter.scope())?;
    let (child_tx, parent_tx) = (resolve(&store, &scoped, child, "--child")?, resolve(&store, &scoped, parent, "--parent")?);
    let (Some(child_tx), Some(parent_tx)) = (child_tx, parent_tx) else {
        eprintln!("Nothing was linked — pass the id from the list, a narrower query, or a filter (--month, --account …).");
        std::process::exit(1);
    };
    store.link_reimbursement(child_tx.id, parent_tx.id)?;
    println!(
        "Linked: {} {} ({}) reimburses {} {} ({})",
        child_tx.date, child_tx.payee, child_tx.id, parent_tx.date, parent_tx.payee, parent_tx.id
    );
    eprintln!("Undo: glean undo");
    Ok(())
}

/// The one transaction `arg` names, or `None` after listing the candidates
/// when a query matches several.
fn resolve(store: &GleanStore, scoped: &[Transaction], arg: &str, flag: &str) -> Result<Option<Transaction>> {
    if let Ok(id) = Uuid::parse_str(arg.trim()) {
        let all = store.export_transactions(None, None)?;
        return match all.into_iter().find(|t| t.id == id) {
            Some(t) => Ok(Some(t)),
            None => bail!("{flag} {id}: transaction not found — nothing was linked; find ids with `glean search`"),
        };
    }
    let hits: Vec<&Transaction> = scoped.iter().filter(|t| t.matches_query(arg)).collect();
    match hits.as_slice() {
        [] => bail!("{flag} {arg:?} matches no transaction{} — nothing was linked", in_filter(scoped, store)),
        [one] => Ok(Some((*one).clone())),
        many => {
            println!("{flag} {arg:?} matches {} transactions:", many.len());
            for t in many {
                println!("  {}  {}  {:>12}  {}", t.id, t.date, t.household().plain(), t.payee);
            }
            Ok(None)
        }
    }
}

fn in_filter(scoped: &[Transaction], store: &GleanStore) -> &'static str {
    match store.export_transactions(None, None) {
        Ok(all) if all.len() != scoped.len() => " in this filter",
        _ => "",
    }
}
