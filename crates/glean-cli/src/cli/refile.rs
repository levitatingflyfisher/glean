//! `glean refile` — move transactions that sit in the wrong month's journal
//! (an import before October 2026 wrote a whole batch to its earliest month)
//! into their own `YYYY/MM-month.journal`.
//!
//! clig: the default is a dry run that lists what would move and changes
//! nothing; `--apply` does it. There is no prompt to answer, so off a
//! terminal it behaves the same — without `--apply`, nothing is written.

use anyhow::{Context, Result};
use glean_core::store::{GleanStore, RefileSummary};
use std::path::Path;

pub fn run(journal_dir: &Path, apply: bool, json: bool) -> Result<()> {
    let mut store = GleanStore::from_dir(journal_dir)
        .with_context(|| format!("Failed to open: {}", journal_dir.display()))?;
    let summary = if apply { store.refile()? } else { store.refile_plan()? };
    if json {
        let mut v = serde_json::to_value(&summary)?;
        v["applied"] = serde_json::Value::Bool(apply && summary.total > 0);
        println!("{}", serde_json::to_string_pretty(&v)?);
        return Ok(());
    }
    report(&summary, apply);
    Ok(())
}

fn report(s: &RefileSummary, apply: bool) {
    if s.total == 0 {
        println!("Every transaction is already in its own month's journal. Nothing to move.");
    } else {
        let voided: usize = s.moves.iter().map(|m| m.voided).sum();
        let voided = if voided > 0 { format!(" ({voided} voided)") } else { String::new() };
        let verb = if apply { "Moved" } else { "Would move" };
        println!("{verb} {} transaction(s){voided} to their own month's journal:", s.total);
        let width = s.moves.iter().map(|m| m.from.len()).max().unwrap_or(0);
        for m in &s.moves {
            let v = if m.voided > 0 { format!(" ({} voided)", m.voided) } else { String::new() };
            println!("  {:<width$}  →  {}   {}{v}", m.from, m.to, m.transactions);
        }
    }
    if s.left_without_id > 0 {
        println!(
            "{} misfiled transaction(s) have no glean-id and stay where they are — \
             their identity is their file and line; move them by hand if you want.",
            s.left_without_id
        );
    }
    if s.total > 0 {
        if apply {
            eprintln!("Undo: glean undo");
        } else {
            eprintln!("Nothing was changed. Run `glean refile --apply` to move them.");
        }
    }
}
