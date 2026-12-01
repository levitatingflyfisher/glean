//! `glean tag add|rm|list|totals` — tags from the command line.
//!
//! Tags are posting-level `key:value` comments (`; trip:alps`), written on
//! every posting of a transaction through `GleanStore::add_tags_many` /
//! `remove_tags` — the same lock-and-rewrite path the GUI uses, all-or-nothing
//! across the ids given. Tags always come in through a repeatable `--tag`, so
//! an id and a tag can never be mistaken for one another.
//!
//! Writes list what they changed, transaction by transaction, and end with
//! the one undo every change shares: `glean undo` puts the journal back
//! exactly — a tag that was on some legs only included, which no inverse
//! `tag rm`/`tag add` could do.
//! Totals come from `GleanStore::scope_totals`, the engine the GUI's filter
//! total and Insights read, so every surface reports the same number.

use anyhow::{bail, Result};
use super::filter::{Filter, Period};
use glean_core::store::{GleanStore, Scope, TagChange, Transaction};
use rust_decimal::Decimal;
use std::path::Path;
use uuid::Uuid;

/// Refuse a malformed tag before opening anything, with the fix in the message.
pub fn check_tags(tags: &[String]) -> Result<()> {
    for t in tags {
        if Scope::tag(t).validate().is_err() {
            bail!("invalid tag {t:?}: a tag is key:value with exactly one ':' and no spaces, commas or ';' — e.g. --tag trip:alps");
        }
    }
    Ok(())
}

/// Look every id up before writing, so a typo names itself and changes nothing.
fn find_all<'a>(all: &'a [Transaction], ids: &[Uuid]) -> Result<Vec<&'a Transaction>> {
    ids.iter()
        .map(|id| match all.iter().find(|t| t.id == *id) {
            Some(tx) => Ok(tx),
            None => bail!("transaction {id} not found — nothing was changed; find ids with `glean search`"),
        })
        .collect()
}

pub fn add(dir: &Path, ids: &[Uuid], tags: &[String]) -> Result<()> {
    check_tags(tags)?;
    let mut store = GleanStore::from_dir(dir)?;
    let all = store.export_transactions(None, None)?;
    let txs = find_all(&all, ids)?;
    let changes = store.add_tags_many(ids, tags)?;
    report(&txs, &changes, "+", "already tagged");
    // Count every transaction whose journal lines were written — a leg
    // completion included — so the total agrees with the lines above it.
    let n = changes.iter().filter(|c| !c.tags.is_empty() || !c.partial.is_empty()).count();
    println!("Tagged {n} transaction(s) with {}", tags.join(", "));
    Ok(())
}

pub fn rm(dir: &Path, ids: &[Uuid], tags: &[String]) -> Result<()> {
    check_tags(tags)?;
    let mut store = GleanStore::from_dir(dir)?;
    let all = store.export_transactions(None, None)?;
    let txs = find_all(&all, ids)?;
    let changes = store.remove_tags(ids, tags)?;
    report(&txs, &changes, "-", "not tagged");
    let n = changes.iter().filter(|c| !c.tags.is_empty()).count();
    println!("Untagged {n} transaction(s): {}", tags.join(", "));
    Ok(())
}

/// One stderr line per transaction — what changed, or why nothing did — then
/// the universal undo, once, when anything changed.
fn report(txs: &[&Transaction], changes: &[TagChange], sign: &str, noop: &str) {
    let mut changed = false;
    for change in changes {
        let Some(tx) = txs.iter().find(|t| t.id == change.id) else { continue };
        if change.tags.is_empty() && change.partial.is_empty() {
            eprintln!("{} {}: {noop}, left alone", tx.date, tx.payee);
            continue;
        }
        changed = true;
        if !change.tags.is_empty() {
            let what = change.tags.iter().map(|t| format!("{sign}{t}")).collect::<Vec<_>>().join(" ");
            eprintln!("{} {}: {what}", tx.date, tx.payee);
        }
        let completed: Vec<&String> = change.partial.iter().filter(|t| !change.tags.contains(*t)).collect();
        if !completed.is_empty() {
            let what = completed.iter().map(|t| t.as_str()).collect::<Vec<_>>().join(", ");
            eprintln!("{} {}: {what} now on every posting (it was on some already)", tx.date, tx.payee);
        }
    }
    if changed {
        eprintln!("Undo: glean undo");
    }
}

pub fn list(dir: &Path, filter: &Filter, json: bool) -> Result<()> {
    let store = GleanStore::from_dir(dir)?;
    let rows = store.tag_summaries(&filter.scope())?;
    if json {
        let v: Vec<serde_json::Value> = rows
            .iter()
            .map(|r| serde_json::json!({
                "tag": r.tag,
                "transactions": r.transactions,
                "expenses": r.expenses.to_string(),
                "income": r.income.to_string(),
            }))
            .collect();
        println!("{}", serde_json::to_string_pretty(&v)?);
        return Ok(());
    }
    if rows.is_empty() {
        if filter.is_unfiltered() && filter.period == Period::All {
            eprintln!("No tags yet — add one with `glean tag add <ID> --tag key:value`");
        } else {
            eprintln!("No tagged transactions match this filter — try `glean tag list` with none");
        }
        return Ok(());
    }
    let width = rows.iter().map(|r| r.tag.len()).max().unwrap_or(3).max(3);
    println!("{:<width$}  {:>6}  {:>12}", "TAG", "TXNS", "NET EXPENSES");
    for r in &rows {
        println!("{:<width$}  {:>6}  {:>12}", r.tag, r.transactions, r.expenses);
    }
    Ok(())
}

pub fn totals(dir: &Path, tag: &str, filter: &Filter, json: bool) -> Result<()> {
    check_tags(&[tag.to_string()])?;
    let store = GleanStore::from_dir(dir)?;
    if !store.list_all_tags()?.iter().any(|t| t == tag) {
        bail!("no transaction carries the tag {tag} — see the tags in use with `glean tag list`");
    }
    let mut scope = filter.scope();
    if !scope.tags.iter().any(|t| t == tag) {
        scope.tags.insert(0, tag.to_string());
    }
    let t = store.scope_totals(&scope)?;
    // Name what else narrowed it (an --account, a --payee, another --tag),
    // so a filtered total never reads as the tag's whole cost.
    let mut also = filter.criteria.clone();
    also.tags.retain(|x| x != tag);
    let period = if also.is_everything() {
        filter.period.label()
    } else {
        format!("{} · {}", filter.period.label(), also.describe())
    };

    if json {
        let rows = |v: &[(String, Decimal)]| -> Vec<serde_json::Value> {
            v.iter().map(|(a, d)| serde_json::json!({"account": a, "amount": d.to_string()})).collect()
        };
        let v = serde_json::json!({
            "tag": tag,
            "period": period,
            "transactions": t.transactions,
            "expenses": t.expenses.to_string(),
            "income": t.income.to_string(),
            "expense_categories": rows(&t.expense_categories),
            "income_categories": rows(&t.income_categories),
        });
        println!("{}", serde_json::to_string_pretty(&v)?);
        return Ok(());
    }

    let width = t.expense_categories.iter().chain(&t.income_categories)
        .map(|(a, _)| a.len()).max().unwrap_or(0).max(14);
    println!("{tag} — {} transactions ({period})", t.transactions);
    println!();
    println!("Expenses");
    for (a, d) in &t.expense_categories {
        println!("  {a:<width$}  {d:>12}");
    }
    println!("  {:<width$}  {:>12}", "Net expenses", t.expenses);
    if !t.income_categories.is_empty() {
        println!();
        println!("Income");
        for (a, d) in &t.income_categories {
            println!("  {a:<width$}  {d:>12}");
        }
        println!("  {:<width$}  {:>12}", "Net income", t.income);
    }
    Ok(())
}
