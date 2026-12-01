use anyhow::{bail, Context, Result};
use glean_core::store::{DuplicatePair, GleanStore, VoidedTx};
use std::collections::HashSet;
use std::path::Path;
use uuid::Uuid;

use super::confirm::{confirm, EXIT_REFUSED};

fn open(dir: &Path) -> Result<GleanStore> {
    GleanStore::from_dir(dir).with_context(|| format!("Failed to open: {}", dir.display()))
}

fn print_voided(rows: &[VoidedTx], json: bool) -> Result<()> {
    if json {
        println!("{}", serde_json::to_string_pretty(rows)?);
        return Ok(());
    }
    if rows.is_empty() { println!("No voided transactions."); return Ok(()); }
    println!("{:<12}  {:>10}  {:<34}  Reason", "Date", "Amount", "Payee");
    for v in rows {
        let amt = v.amount.map(|a| a.to_string()).unwrap_or_else(|| "—".into());
        let reason = if v.legacy { "(legacy — run `glean void --migrate`)".to_string() } else { v.reason.clone().unwrap_or_default() };
        println!("{:<12}  {:>10}  {:<34}  {}", v.date.to_string(), amt, ellipsize(&v.payee, 34), reason);
    }
    Ok(())
}

fn ellipsize(s: &str, max: usize) -> String {
    if s.chars().count() <= max { s.to_string() } else { let mut o: String = s.chars().take(max - 1).collect(); o.push('…'); o }
}

fn done(voided: usize, skipped: &[Uuid]) {
    // No undo to offer when nothing was voided — which `--detect --yes` can now
    // produce, having skipped every pair for a reviewed void side.
    let undo = if voided > 0 { " Undo with: glean undo" } else { "" };
    println!("Voided {voided} transaction(s).{undo}");
    if !skipped.is_empty() {
        println!("Skipped {} reviewed transaction(s) — pass --force to include them.", skipped.len());
    }
}

#[allow(clippy::too_many_arguments)]
pub fn run(
    dir: &Path, ids: &[Uuid], query: Option<&str>, detect: bool, list: bool, migrate: bool,
    reason: Option<&str>, force: bool, yes: bool, json: bool, year: Option<i32>,
    window: Option<u32>,
) -> Result<()> {
    let modes = [!ids.is_empty(), query.is_some(), detect, list, migrate].iter().filter(|b| **b).count();
    if modes != 1 {
        eprintln!("give exactly one of: <ID>..., --query, --detect, --list, --migrate");
        std::process::exit(EXIT_REFUSED);
    }
    let reason = reason.unwrap_or("duplicate");
    let mut store = open(dir)?;

    if list {
        return print_voided(&store.list_voided()?, json);
    }
    if migrate {
        let dry = store.migrate_void_markers(true)?;
        if dry.legacy_found == 0 { println!("No legacy voided blocks; nothing to migrate."); return Ok(()); }
        println!("{} legacy voided block(s) in {} file(s) will get a marker:", dry.legacy_found, dry.files.len());
        for f in &dry.files { println!("  {f}"); }
        if !confirm("Write markers?", yes)? { println!("Aborted."); return Ok(()); }
        let real = store.migrate_void_markers(false)?;
        println!("Marked {} block(s).", real.marked);
        return Ok(());
    }
    if !ids.is_empty() {
        // The user typed the ids — no preview, no prompt. Reviewed ones are
        // refused outright (not skipped) so a single id gets a single answer.
        // Check every id before writing any of them: voiding ids one at a time
        // let an earlier id in the list be voided for real and then fail on a
        // later one, so the run reported pure failure while the journal had
        // already changed.
        let all = store.export_transactions(None, None)?;
        for &id in ids {
            let Some(tx) = all.iter().find(|t| t.id == id) else {
                bail!("transaction {id} not found");
            };
            if tx.reviewed && !force {
                bail!("transaction {id} is reviewed; pass --force to void it anyway");
            }
        }
        let s = store.void_many(ids, reason, force)?;
        done(s.voided, &s.skipped_reviewed);
        return Ok(());
    }
    if let Some(q) = query {
        let all = store.export_transactions(year, None)?;
        let hits: Vec<_> = all.iter().filter(|t| (force || !t.reviewed) && t.matches_query(q)).collect();
        if hits.is_empty() { println!("No pending transactions match {q:?}."); return Ok(()); }
        println!("{} transaction(s) matching {q:?}:", hits.len());
        for t in &hits {
            let amt = t.postings.iter().filter(|p| p.amount > rust_decimal::Decimal::ZERO).map(|p| p.amount).sum::<rust_decimal::Decimal>();
            println!("  {}  {:>10}  {}", t.date, amt, ellipsize(&t.payee, 44));
        }
        if !confirm(&format!("Void {} transaction(s)?", hits.len()), yes)? { println!("Aborted."); return Ok(()); }
        let ids: Vec<Uuid> = hits.iter().map(|t| t.id).collect();
        let s = store.void_many(&ids, reason, force)?;
        done(s.voided, &s.skipped_reviewed);
        return Ok(());
    }
    // --detect
    let year = year.unwrap_or_else(|| chrono::Datelike::year(&chrono::Local::now()));
    // `--window`'s range (0..=VOID_WINDOW_MAX_DAYS) and its `requires =
    // "detect"` are both enforced by clap's own value parser (main.rs) before
    // this function is even called, so a bad value never reaches here — and
    // never opens the store first, unlike a check placed after `open(dir)?`
    // above would have.
    let pairs = match window {
        Some(w) => store.detect_duplicates_with_window(year, w)?,
        None => store.detect_duplicates(year)?,
    };
    if json { println!("{}", serde_json::to_string_pretty(&pairs)?); return Ok(()); }
    let (actionable, blocked): (Vec<&DuplicatePair>, Vec<&DuplicatePair>) = pairs.iter().partition(|p| p.blocker.is_none());
    if pairs.is_empty() { println!("No duplicate pairs found for {year}."); return Ok(()); }
    // Both sides of every pair are inside `year` (pass (a)'s SQL and pass (b)'s
    // export both scope to it), so one load answers "is the void side
    // reviewed?" for the preview tag and for the `--yes` guard below.
    let reviewed: HashSet<Uuid> = store
        .export_transactions(Some(year), None)?
        .into_iter()
        .filter(|t| t.reviewed)
        .map(|t| t.id)
        .collect();
    if !actionable.is_empty() {
        println!("{} duplicate pair(s) — the VOID side will be commented out:", actionable.len());
        for p in &actionable {
            // Each side gets its own date (a widened --window can make them
            // differ), with a signed `(Δ+nd)` / `(Δ-nd)` marker on the keep
            // line — relative to keep, so a card payment posted 3 days after
            // the bank side reads `(Δ+3d)`, not an unsigned "3 days apart
            // somehow". Omitted when the two sides land on the same day.
            // Actionable pairs only — a blocked pair is never voided, so its
            // date spread is not the point being made there.
            let delta_days = (p.void_date - p.keep_date).num_days();
            let delta_marker = if delta_days == 0 {
                String::new()
            } else {
                format!(" (Δ{}{}d)", if delta_days > 0 { "+" } else { "-" }, delta_days.abs())
            };
            println!("  {}  {:>10}{delta_marker}  keep: {} [{}]", p.keep_date, p.amount, ellipsize(&p.keep_payee, 30), p.keep_account);
            // The void line has no amount column, so its "void:" is padded to
            // land under the keep line's "keep:" — 14 spaces covers the gap
            // a bare date+amount prefix leaves (2 + amount width 10 + 2),
            // plus the same delta marker WIDTH the keep line just spent.
            // Width, not `delta_marker.len()`: `Δ` (U+0394) is 2 UTF-8 bytes
            // but a single terminal column, so byte length overpads by one
            // and shifts "void:" a column right of "keep:".
            let void_pad = " ".repeat(14 + delta_marker.chars().count());
            println!("  {}{void_pad}void: {} [{}]{}{}", p.void_date, ellipsize(&p.void_payee, 30), p.void_account,
                if reviewed.contains(&p.void) { "  [reviewed]" } else { "" },
                p.survivor_recat.as_deref().map(|a| format!("  (survivor's offset → {a})")).unwrap_or_default());
        }
    }
    if !blocked.is_empty() {
        println!("\nneeds categorizing, not voiding:");
        for p in &blocked { println!("  {}  {:>10}  {}  — {}", p.date, p.amount, ellipsize(&p.keep_payee, 30), p.blocker.as_deref().unwrap_or("")); }
    }
    if actionable.is_empty() { return Ok(()); }
    if !confirm(&format!("Void {} transaction(s)?", actionable.len()), yes)? { println!("Aborted."); return Ok(()); }
    // `void_duplicate` may void a reviewed transaction where `void`/`void
    // --query` may not, because the preview above plus the `[y/N]` (or, in the
    // GUI, the per-pair button) *is* the consent. Under `--yes` there is
    // neither a confirmation nor per-pair granularity, so that consent does
    // not exist and the reviewed guard applies again — unless `--force` says
    // otherwise, which is what `--force` means everywhere else in this command.
    let (to_void, skipped): (Vec<DuplicatePair>, Vec<DuplicatePair>) = if yes && !force {
        actionable.into_iter().cloned().partition(|p| !reviewed.contains(&p.void))
    } else {
        (actionable.into_iter().cloned().collect(), Vec::new())
    };
    // One call, not a loop: `void_duplicates` refuses the whole list up front,
    // composes every pair's edits into a single write and rebuilds the cache
    // once. Looping `void_duplicate` aborted mid-list with the journal already
    // changed and nothing printed, and each iteration acted on pairs computed
    // against a cache the previous one had invalidated.
    let n = store.void_duplicates(&to_void)?;
    done(n, &[]);
    // `glean unvoid` uncomments the copy this voided; it does not move the
    // survivor's offset back. Say so rather than let `done`'s undo hint imply
    // a reversal it cannot perform.
    let moved = to_void.iter().filter(|p| p.survivor_recat.is_some()).count();
    if moved > 0 {
        println!("Note: {moved} survivor offset(s) were recategorized (see the void marker); \
                  glean unvoid restores the voided copy but does not move the offset back — \
                  `glean undo` reverses both.");
    }
    if !skipped.is_empty() {
        println!("Skipped {} pair(s): the void side is reviewed — pass --force to include them.", skipped.len());
    }
    Ok(())
}

pub fn run_unvoid(dir: &Path, ids: &[Uuid]) -> Result<()> {
    if ids.is_empty() { bail!("give at least one transaction id"); }
    let mut store = open(dir)?;
    // All-or-nothing: an unknown or not-voided id anywhere in the list is
    // refused before any journal is written (see `GleanStore::unvoid_many`).
    let restored = store.unvoid_many(ids)?;
    println!("Restored {restored} transaction(s).");
    Ok(())
}
