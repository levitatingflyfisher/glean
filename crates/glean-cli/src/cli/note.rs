//! `glean note show|set|clear` — the CLI side of the GUI's transaction memo.
//!
//! The note is the journal's `; glean-notes:` comment, written through
//! `GleanStore::set_notes` (the same lock-and-rewrite path the GUI uses).
//! Reading and writing are separate verbs so a stray argument can never turn
//! a look into an overwrite; a write that replaces or removes a note prints
//! the old text, so a typo can be put back.

use anyhow::{bail, Result};
use glean_core::{models::transaction::Transaction, store::GleanStore};
use std::path::Path;
use uuid::Uuid;

fn find(store: &GleanStore, id: Uuid) -> Result<Transaction> {
    match store.export_transactions(None, None)?.into_iter().find(|t| t.id == id) {
        Some(tx) => Ok(tx),
        None => bail!("transaction {id} not found — find its id with `glean search`"),
    }
}

fn current(tx: &Transaction) -> Option<&str> {
    tx.notes.as_deref().filter(|n| !n.is_empty())
}

pub fn show(dir: &Path, id: Uuid) -> Result<()> {
    let store = GleanStore::from_dir(dir)?;
    let tx = find(&store, id)?;
    match current(&tx) {
        // The note is the product, so it goes to stdout alone.
        Some(n) => println!("{n}"),
        None => eprintln!("{} {} has no note", tx.date, tx.payee),
    }
    Ok(())
}

pub fn set(dir: &Path, id: Uuid, text: &str) -> Result<()> {
    if text.trim().is_empty() {
        bail!("empty note — to remove a note, run `glean note clear {id}`");
    }
    let mut store = GleanStore::from_dir(dir)?;
    let tx = find(&store, id)?;
    store.set_notes(id, text)?;
    eprintln!("Noted {} {}: {}", tx.date, tx.payee, text.trim());
    if let Some(old) = current(&tx) {
        eprintln!("Replaced: {old}");
    }
    Ok(())
}

pub fn clear(dir: &Path, id: Uuid) -> Result<()> {
    let mut store = GleanStore::from_dir(dir)?;
    let tx = find(&store, id)?;
    let Some(old) = current(&tx).map(str::to_owned) else {
        eprintln!("{} {} has no note", tx.date, tx.payee);
        return Ok(());
    };
    store.set_notes(id, "")?;
    eprintln!("Cleared note on {} {}: {old}", tx.date, tx.payee);
    Ok(())
}
