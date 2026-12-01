//! `glean note show|set|clear` - the CLI side of the GUI's transaction memo.
//!
//! The note is the journal's `; glean-notes:` comment, written through
//! `GleanStore::set_notes` / `GleanStore::apply_transaction_edits` (the same
//! lock-and-rewrite path the GUI uses). Reading and writing are separate verbs
//! so a stray argument can never turn a look into an overwrite; a write that
//! replaces or removes a note prints the old text, so a typo can be put back.

use anyhow::{bail, Context, Result};
use glean_core::{
    models::transaction::Transaction,
    store::{GleanStore, TransactionEdit},
};
use serde::Deserialize;
use std::collections::HashMap;
use std::fs::File;
use std::io::{self, BufRead, BufReader};
use std::path::Path;
use uuid::Uuid;

#[derive(Deserialize)]
struct BatchNote {
    id: Uuid,
    note: String,
}

fn find(store: &GleanStore, id: Uuid) -> Result<Transaction> {
    match store.export_transactions(None, None)?.into_iter().find(|t| t.id == id) {
        Some(tx) => Ok(tx),
        None => bail!("transaction {id} not found - find its id with `glean search`"),
    }
}

fn current(tx: &Transaction) -> Option<&str> {
    tx.notes.as_deref().filter(|n| !n.is_empty())
}

fn is_empty_note(text: &str) -> bool {
    text.chars().all(|c| c.is_whitespace() || c.is_control())
}

fn read_lines(reader: impl BufRead, label: &str) -> Result<Vec<String>> {
    let mut lines = Vec::new();
    for line in reader.lines() {
        lines.push(line.with_context(|| format!("failed to read {label}"))?);
    }
    Ok(lines)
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

pub fn set(dir: &Path, id: Uuid, text: &str, dry_run: bool) -> Result<()> {
    if is_empty_note(text) {
        bail!("empty note - to remove a note, run `glean note clear {id}`");
    }
    let mut store = GleanStore::from_dir(dir)?;
    let tx = find(&store, id)?;
    if dry_run {
        eprintln!("Would note {} {}: {}", tx.date, tx.payee, text.trim());
        if let Some(old) = current(&tx) {
            eprintln!("Would replace: {old}");
        }
        println!("Nothing was written (--dry-run).");
        return Ok(());
    }
    store.set_notes(id, text)?;
    eprintln!("Noted {} {}: {}", tx.date, tx.payee, text.trim());
    if let Some(old) = current(&tx) {
        eprintln!("Replaced: {old}");
    }
    Ok(())
}

pub fn set_batch(dir: &Path, from_file: &Path, dry_run: bool) -> Result<()> {
    let lines = if from_file == Path::new("-") {
        read_lines(BufReader::new(io::stdin().lock()), "stdin")?
    } else {
        let label = from_file.display().to_string();
        let file = File::open(from_file).with_context(|| format!("failed to open {label}"))?;
        read_lines(BufReader::new(file), &label)?
    };

    let mut store = GleanStore::from_dir(dir)?;
    let by_id: HashMap<Uuid, Transaction> = store
        .export_transactions(None, None)?
        .into_iter()
        .map(|tx| (tx.id, tx))
        .collect();

    let mut seen: HashMap<Uuid, usize> = HashMap::new();
    let mut resolved: Vec<(&Transaction, String)> = Vec::new();

    for (idx, line) in lines.iter().enumerate() {
        let line_no = idx + 1;
        let raw = if idx == 0 {
            line.strip_prefix('\u{feff}').unwrap_or(line.as_str())
        } else {
            line.as_str()
        };
        if raw.trim().is_empty() {
            continue;
        }
        let entry: BatchNote = serde_json::from_str(raw).map_err(|e| {
            anyhow::anyhow!(
                "line {line_no}: invalid JSON note entry ({e}) - expected {{\"id\": \"<UUID>\", \"note\": \"<TEXT>\"}}; nothing was changed"
            )
        })?;
        if is_empty_note(&entry.note) {
            bail!(
                "line {line_no}: empty note for transaction {} - nothing was changed; to remove a note, run `glean note clear {}`",
                entry.id,
                entry.id
            );
        }
        if let Some(first_line) = seen.insert(entry.id, line_no) {
            bail!(
                "line {line_no}: duplicate transaction {} (already seen on line {first_line}) - nothing was changed",
                entry.id
            );
        }
        let Some(tx) = by_id.get(&entry.id) else {
            bail!(
                "line {line_no}: transaction {} not found - nothing was changed; find ids with `glean search`",
                entry.id
            );
        };
        resolved.push((tx, entry.note));
    }

    if resolved.is_empty() {
        if dry_run {
            println!("Nothing to note (0 entries). Nothing was written (--dry-run).");
        } else {
            println!("No notes in input; nothing was changed.");
        }
        return Ok(());
    }

    if dry_run {
        for (tx, note) in &resolved {
            eprintln!("Would note {} {}: {}", tx.date, tx.payee, note.trim());
            if let Some(old) = current(tx) {
                eprintln!("Would replace: {old}");
            }
        }
        println!(
            "Would note {} transaction(s). Nothing was written (--dry-run).",
            resolved.len()
        );
        return Ok(());
    }

    let edits: Vec<TransactionEdit> = resolved
        .iter()
        .map(|(tx, note)| TransactionEdit {
            tx_id: tx.id,
            set_notes: Some(Some(note.clone())),
            ..Default::default()
        })
        .collect();
    let n = edits.len();
    let desc = format!(
        "Edited notes on {n} transaction{}",
        if n == 1 { "" } else { "s" }
    );
    store.apply_transaction_edits(&edits, Some(&desc))?;

    for (tx, note) in &resolved {
        eprintln!("Noted {} {}: {}", tx.date, tx.payee, note.trim());
        if let Some(old) = current(tx) {
            eprintln!("Replaced: {old}");
        }
    }
    println!("Noted {n} transaction(s)");
    eprintln!("Undo: glean undo");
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
