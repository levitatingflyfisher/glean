//! `glean undo` / `glean redo` — step through the one history every surface
//! shares (`.glean/undo/`, WP-01). The desktop's Ctrl+Z, the terminal UI's
//! `u` and these commands all move the same cursor.
//!
//! `glean undo --batch <id>` still removes one named import: when that import
//! is the latest change it is simply undone; otherwise its transactions are
//! stripped out as a new change — which is itself undoable.
//!
//! Undo and redo work on the folder without loading the journals
//! (`GleanStore::undo_in`), so a journal that no longer parses — a bad hand
//! edit, a sync conflict kept by mistake — can still be stepped back from.

use anyhow::{bail, Context, Result};
use glean_core::store::{GleanStore, ImportBatch, UndoInfo};
use std::path::Path;

fn open(journal_dir: &Path) -> Result<GleanStore> {
    GleanStore::from_dir(journal_dir)
        .with_context(|| format!("Failed to open: {}", journal_dir.display()))
}

/// `glean undo [--batch ID] [--json]`.
pub fn run(journal_dir: &Path, batch: Option<&str>, json: bool) -> Result<()> {
    json_errors(json, || match batch {
        None => {
            let info = GleanStore::undo_in(journal_dir, None)?;
            report(&info, "Undid", "glean redo", json)
        }
        Some(id) => undo_batch(journal_dir, id, json),
    })
}

/// `glean redo [--json]`.
pub fn run_redo(journal_dir: &Path, json: bool) -> Result<()> {
    json_errors(json, || {
        let info = GleanStore::redo_in(journal_dir, None)?;
        report(&info, "Redid", "glean undo", json)
    })
}

/// Under `--json` a failure is a JSON object on stderr, `{"error": "…"}`, and
/// exit 1 — a script asked for JSON and should not have to parse prose to
/// learn why. Without `--json` the error goes back to `main` as usual.
fn json_errors(json: bool, f: impl FnOnce() -> Result<()>) -> Result<()> {
    match f() {
        Err(e) if json => {
            let v = serde_json::json!({ "error": format!("{e:#}") });
            eprintln!("{v}");
            std::process::exit(1);
        }
        other => other,
    }
}

/// `glean undo --list [--limit N] [--json]`. `--limit 0` lists everything —
/// it used to list nothing and then claim there was no history.
pub fn list(journal_dir: &Path, limit: usize, json: bool) -> Result<()> {
    json_errors(json, || list_inner(journal_dir, limit, json))
}

fn list_inner(journal_dir: &Path, limit: usize, json: bool) -> Result<()> {
    let limit = if limit == 0 { usize::MAX } else { limit };
    let entries = GleanStore::undo_history_in(journal_dir, limit)?;
    if json {
        println!("{}", serde_json::to_string_pretty(&entries)?);
        return Ok(());
    }
    if entries.is_empty() {
        eprintln!("Nothing to undo yet — every change glean makes will be listed here.");
        return Ok(());
    }
    println!("{:<12}  {:<20}  WHAT", "ID", "WHEN");
    for e in &entries {
        let note = if e.undone { "   (undone — `glean redo` brings it back)" } else { "" };
        println!("{:<12}  {:<20}  {}{note}", e.id, when(&e.at), e.description);
    }
    let next = entries.iter().find(|e| !e.undone);
    if let Some(n) = next {
        eprintln!("\n`glean undo` reverses the newest not yet undone: {}", n.description);
    }
    Ok(())
}

/// Unified JSON schema returned by `glean undo --batch <id> --json` whether
/// the batch sat at the undo head or deeper in history (`GL-09`).
#[derive(Debug, serde::Serialize)]
struct UndoBatchJson {
    batch_id: String,
    mode: &'static str,
    tx_removed: usize,
    deposits_restored: usize,
    journal_files_touched: Vec<String>,
    undo_entry: Option<UndoInfo>,
}

fn undo_batch(journal_dir: &Path, id: &str, json: bool) -> Result<()> {
    let mut store = open(journal_dir)?;
    let entry = find_batch(&store, id)?;
    // When the batch is at the undo head, undo it directly so `glean redo`
    // restores it cleanly, while emitting the same unified JSON schema.
    if let Some(head) = store.undo_status()?.undo {
        if head.import_batch.as_deref() == Some(entry.batch_id.as_str()) {
            let info = store.undo(Some(&head.id))?;
            if json {
                let payload = UndoBatchJson {
                    batch_id: entry.batch_id.clone(),
                    mode: "undo_head",
                    tx_removed: entry.tx_count,
                    deposits_restored: 0,
                    journal_files_touched: entry.journal_files.clone(),
                    undo_entry: Some(info),
                };
                println!("{}", serde_json::to_string_pretty(&payload)?);
                return Ok(());
            }
            return report(&info, "Undid", "glean redo", false);
        }
    }
    // Newer changes sit on top of it: remove this batch's transactions as a
    // forward undoable change.
    let result = store
        .remove_import_batch(&entry.batch_id)
        .context("Failed to remove the import")?;
    if json {
        let undo_entry = store.undo_status()?.undo;
        let payload = UndoBatchJson {
            batch_id: result.batch_id.clone(),
            mode: "remove_batch",
            tx_removed: result.tx_removed,
            deposits_restored: result.deposits_restored,
            journal_files_touched: result.journal_files_touched.clone(),
            undo_entry,
        };
        println!("{}", serde_json::to_string_pretty(&payload)?);
        return Ok(());
    }
    println!(
        "Removed {} transaction(s) of batch {} ({} from {}) from: {}",
        result.tx_removed,
        entry.batch_id,
        entry.committed_at,
        entry.source_file,
        result.journal_files_touched.join(", "),
    );
    eprintln!("Changed your mind? `glean undo` puts them back.");
    Ok(())
}

fn report(info: &UndoInfo, verb: &str, other: &str, json: bool) -> Result<()> {
    if json {
        println!("{}", serde_json::to_string_pretty(info)?);
        return Ok(());
    }
    println!("{verb}: {}", info.description);
    println!("  ({}; {})", when(&info.at), info.files.join(", "));
    eprintln!("`{other}` reverses this.");
    Ok(())
}

/// `2026-10-02T14:03:11Z` → local `2026-10-02 08:03`.
fn when(at: &str) -> String {
    chrono::DateTime::parse_from_rfc3339(at)
        .map(|t| t.with_timezone(&chrono::Local).format("%Y-%m-%d %H:%M").to_string())
        .unwrap_or_else(|_| at.to_string())
}

/// The shortest prefix `--batch` takes, as git's shortest abbreviation.
const MIN_PREFIX: usize = 4;

/// The import `id` names: the full id, or — like git — a prefix of exactly
/// one id in the history. An ambiguous prefix lists every match.
fn find_batch(store: &GleanStore, id: &str) -> Result<ImportBatch> {
    let all = store.list_recent_import_batches(usize::MAX)?;
    if let Some(e) = all.iter().find(|e| e.batch_id == id) {
        return Ok(e.clone());
    }
    let id = id.to_ascii_lowercase();
    if id.chars().count() < MIN_PREFIX {
        bail!(
            "--batch {id:?} is too short: give at least {MIN_PREFIX} characters of the id \
             (`glean import` prints it; `glean undo --list` shows the history)."
        );
    }
    let mut hits: Vec<ImportBatch> = all.into_iter().filter(|e| e.batch_id.starts_with(&id)).collect();
    match hits.len() {
        1 => Ok(hits.remove(0)),
        0 => bail!(
            "Batch not found in import history: {id}\n\
             Use the id (or its first few characters) from the import's success line \
             (`Batch <id> — undo with: …`); `glean undo --list` shows the history."
        ),
        n => {
            let list: Vec<String> = hits
                .iter()
                .map(|e| format!("  {}  {}  {}", e.batch_id, e.committed_at, e.source_file))
                .collect();
            bail!(
                "--batch {id} matches {n} imports — nothing was changed. Give more of the id:\n{}",
                list.join("\n")
            )
        }
    }
}
