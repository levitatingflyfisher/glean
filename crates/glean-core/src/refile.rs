//! `glean refile` — move transactions that sit in the wrong month's journal
//! into `YYYY/MM-month.journal` for their own date.
//!
//! Until October 2026 an import wrote its whole batch to the file of its
//! earliest transaction, so a year-long statement left eleven months of
//! transactions in January's file. This is the one-time tidy-up.
//!
//! What moves, and what stays (the rules the tests pin):
//!
//! - Only month journals take part: a file at `YYYY/MM-<anything>.journal`
//!   under the journal dir. `accounts.journal`, `glean.toml`, a root
//!   journal and Syncthing conflict copies are never read or written.
//! - A **block** is a live transaction (a `YYYY-MM-DD` header and its
//!   indented lines, with any column-0 `;` comment lines among them) or a
//!   voided one (its commented header and lines, and the `; glean-void:`
//!   marker directly above it). Column-0 `;` comment lines directly above a
//!   block — no blank line between — belong to it and move with it, except a
//!   comment run that starts on the file's first line: that is the file's
//!   preamble and stays.
//! - A block moves when its date's (year, month) differs from its file's.
//!   It goes to the existing month file for that month (the canonical
//!   `MM-monthname.journal` when several exist), or a new canonical one.
//! - A live block with no `; glean-id:` stays where it is and is reported:
//!   its identity is derived from its file and line, so moving it would
//!   change it.
//! - Everything else — directives, periodic/automated blocks, free comments
//!   after a blank line — stays in its file, in place.
//! - Each block's bytes are kept exactly (a last line with no newline gets
//!   one). In the target, a moved block goes before the first existing block
//!   dated after it: after every existing block of the same date, and after
//!   blocks moved in before it with that date (stable). Files that receive
//!   nothing are not reordered.

use crate::{
    error::{GleanError, Result},
    importer::writer::journal_path_for,
    journal_rewriter::{find_voided, is_header_line, strip_void_prefix, VOID_MARKER},
    parser::journal::parse_journal_str,
};
use chrono::{Datelike, NaiveDate};
use rust_decimal::Decimal;
use serde::Serialize;
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

/// One source → target pair of a refile, with how many blocks go that way.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RefileMove {
    /// Journal the blocks are in now, relative to the journal dir, `/`-separated.
    pub from: String,
    /// Journal they belong in.
    pub to: String,
    /// Transactions moved (voided blocks included).
    pub transactions: usize,
    /// Of those, voided blocks.
    pub voided: usize,
}

/// What a refile moves (dry run) or moved (applied).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct RefileSummary {
    pub moves: Vec<RefileMove>,
    /// Blocks moved in all.
    pub total: usize,
    /// Misfiled live transactions left in place because they carry no
    /// `; glean-id:` (their identity is their file and line).
    pub left_without_id: usize,
    /// Month journals written (sources and targets).
    pub files_changed: usize,
}

/// A computed refile: what it does, and every file's new text.
pub(crate) struct Planned {
    pub summary: RefileSummary,
    /// Old text of every month journal (`None` for a target that does not exist yet).
    pub before: Vec<(PathBuf, Option<String>)>,
    /// New text of every changed file.
    pub writes: Vec<(PathBuf, String)>,
}

/// What must be identical before and after: the glean-ids, the number of
/// transactions, every account's total, and the number of voided blocks.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Invariants {
    ids: Vec<String>,
    transactions: usize,
    totals: BTreeMap<String, Decimal>,
    voided: usize,
}

/// `(year, month)` of a month journal, from its path relative to the journal
/// dir: `YYYY/MM-*.journal` with MM in 01..=12. `None` for anything else.
fn month_of(rel: &Path) -> Option<(i32, u32)> {
    let comps: Vec<String> = rel.components().map(|c| c.as_os_str().to_string_lossy().to_string()).collect();
    let [year, file] = comps.as_slice() else { return None };
    if year.len() != 4 || !year.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    if !file.ends_with(".journal") || file.contains(".sync-conflict-") {
        return None;
    }
    let b = file.as_bytes();
    if b.len() < 4 || !b[0].is_ascii_digit() || !b[1].is_ascii_digit() || b[2] != b'-' {
        return None;
    }
    let m: u32 = file[..2].parse().ok()?;
    if !(1..=12).contains(&m) {
        return None;
    }
    Some((year.parse().ok()?, m))
}

fn rel_string(rel: &Path) -> String {
    rel.components().map(|c| c.as_os_str().to_string_lossy()).collect::<Vec<_>>().join("/")
}

/// Every month journal under `journal_dir`, sorted by path.
pub(crate) fn month_journals(journal_dir: &Path) -> Vec<(PathBuf, (i32, u32))> {
    let mut out: Vec<(PathBuf, (i32, u32))> = crate::store::collect_journal_files(journal_dir)
        .into_iter()
        .filter_map(|p| {
            let rel = p.strip_prefix(journal_dir).ok()?.to_path_buf();
            month_of(&rel).map(|ym| (p, ym))
        })
        .collect();
    out.sort();
    out
}

/// A line without its line ending.
fn bare(line: &str) -> &str {
    line.strip_suffix('\n').map(|l| l.strip_suffix('\r').unwrap_or(l)).unwrap_or(line)
}

fn is_blank(line: &str) -> bool {
    bare(line).trim().is_empty()
}

fn is_indented(line: &str) -> bool {
    line.starts_with(' ') || line.starts_with('\t')
}

fn is_voided_header(line: &str) -> bool {
    let l = bare(line);
    l.starts_with(';') && is_header_line(strip_void_prefix(l))
}

/// A block found in a file: lines `start..end`, its date, whether voided,
/// and whether it carries a glean-id.
#[derive(Debug, Clone)]
struct Block {
    start: usize,
    end: usize,
    date: Option<NaiveDate>,
    voided: bool,
    has_id: bool,
}

fn header_date(header: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(header.get(..10)?, "%Y-%m-%d").ok()
}

/// The blocks of a file, in order. `lines` keep their line endings.
fn blocks_of(lines: &[&str]) -> Vec<Block> {
    let mut blocks = Vec::new();
    let mut claimed_until = 0usize; // lines before this belong to an earlier block
    let mut i = 0;
    while i < lines.len() {
        let line = bare(lines[i]);
        let (voided, end) = if !line.starts_with(';') && is_header_line(line) {
            // Live: indented lines and column-0 comments up to a blank line or
            // another column-0 line; trailing column-0 comments are not its own.
            let mut last = i;
            let mut j = i + 1;
            while j < lines.len() {
                let l = lines[j];
                if is_blank(l) || is_voided_header(l) {
                    break;
                }
                if is_indented(l) {
                    last = j;
                } else if !l.starts_with(';') {
                    break;
                }
                j += 1;
            }
            (false, last + 1)
        } else if is_voided_header(lines[i]) {
            let mut j = i + 1;
            while j < lines.len() {
                let l = bare(lines[j]);
                if !l.starts_with(';') {
                    break;
                }
                let s = strip_void_prefix(l);
                if s.trim().is_empty() || !(s.starts_with(' ') || s.starts_with('\t')) {
                    break;
                }
                j += 1;
            }
            (true, j)
        } else {
            i += 1;
            continue;
        };
        let header = if voided { strip_void_prefix(line) } else { line };
        // Attached comments: column-0 `;` lines directly above, not part of an
        // earlier block. A run reaching the first line is the file's preamble
        // and stays — except a voided block's own marker.
        let mut start = i;
        while start > claimed_until && bare(lines[start - 1]).starts_with(';') && !is_blank(lines[start - 1]) {
            start -= 1;
        }
        if start == 0 && start < i {
            start = if voided && i > 0 && bare(lines[i - 1]).starts_with(VOID_MARKER) { i - 1 } else { i };
        }
        let has_id = lines[i..end].iter().any(|l| {
            let s = if voided { strip_void_prefix(bare(l)) } else { bare(l) };
            s.trim_start().starts_with("; glean-id:")
        });
        blocks.push(Block { start, end, date: header_date(header), voided, has_id });
        claimed_until = end;
        i = end;
    }
    blocks
}

fn eol_of(line: &str) -> &'static str {
    if line.ends_with("\r\n") { "\r\n" } else { "\n" }
}

/// A block's text, ending with a line ending.
fn block_text(lines: &[&str], b: &Block) -> String {
    let mut s: String = lines[b.start..b.end].concat();
    if !s.ends_with('\n') {
        s.push_str(eol_of(lines[b.start]));
    }
    s
}

/// `text` with the line ranges in `remove` taken out, along with the blank
/// lines that separated each from what follows (or, at the end of the file,
/// from what precedes).
fn remove_blocks(text: &str, remove: &[(usize, usize)]) -> String {
    let lines: Vec<&str> = text.split_inclusive('\n').collect();
    let mut drop = vec![false; lines.len()];
    for &(s, e) in remove {
        for d in &mut drop[s..e] {
            *d = true;
        }
        let mut j = e;
        while j < lines.len() && is_blank(lines[j]) {
            j += 1;
        }
        if j < lines.len() {
            for d in &mut drop[e..j] {
                *d = true;
            }
        } else {
            for d in &mut drop[e..] {
                *d = true;
            }
            let mut k = s;
            while k > 0 && (is_blank(lines[k - 1]) || drop[k - 1]) {
                k -= 1;
                drop[k] = true;
            }
        }
    }
    lines.iter().zip(&drop).filter(|(_, d)| !**d).map(|(l, _)| *l).collect()
}

/// `text` with each `(date, block)` of `incoming` (already in date order)
/// inserted before the first existing block dated after it.
fn insert_blocks(text: &str, incoming: &[(NaiveDate, String)]) -> String {
    let mut out = text.to_string();
    for (date, block) in incoming {
        let lines: Vec<&str> = out.split_inclusive('\n').collect();
        let blocks = blocks_of(&lines);
        let eol = eol_of(block.split_inclusive('\n').next().unwrap_or("\n"));
        match blocks.iter().find(|b| b.date.is_some_and(|d| d > *date)) {
            Some(b) => {
                let before: String = lines[..b.start].concat();
                let after: String = lines[b.start..].concat();
                out = format!("{before}{block}{eol}{after}");
            }
            None => {
                if !out.is_empty() && !out.ends_with('\n') {
                    out.push_str(eol);
                }
                if !out.is_empty() && !out.ends_with(&format!("{eol}{eol}")) && !out.ends_with("\n\n") {
                    out.push_str(eol);
                }
                out.push_str(block);
            }
        }
    }
    out
}

/// Plan a refile of every month journal under `journal_dir`. Reads the files;
/// writes nothing.
pub(crate) fn plan(journal_dir: &Path) -> Result<Planned> {
    let journals = month_journals(journal_dir);
    let mut texts: Vec<(PathBuf, (i32, u32), String)> = Vec::with_capacity(journals.len());
    for (p, ym) in journals {
        let text = std::fs::read_to_string(&p)?;
        texts.push((p, ym, text));
    }

    // Where each month's blocks go: its existing file (canonical name first),
    // or a new canonical one.
    let mut target_of: HashMap<(i32, u32), PathBuf> = HashMap::new();
    for (p, ym, _) in &texts {
        if *p == journal_path_for(journal_dir, ym.0, ym.1) || !target_of.contains_key(ym) {
            target_of.insert(*ym, p.clone());
        }
    }

    let mut summary = RefileSummary::default();
    let mut removals: HashMap<PathBuf, Vec<(usize, usize)>> = HashMap::new();
    // (date, source index, block index) → text, for stable date ordering.
    let mut incoming: BTreeMap<PathBuf, Vec<(NaiveDate, usize, usize, String)>> = BTreeMap::new();
    let mut pairs: BTreeMap<(String, String), (usize, usize)> = BTreeMap::new();

    for (si, (path, ym, text)) in texts.iter().enumerate() {
        let lines: Vec<&str> = text.split_inclusive('\n').collect();
        for (bi, b) in blocks_of(&lines).iter().enumerate() {
            let Some(date) = b.date else { continue };
            let bym = (date.year(), date.month());
            if bym == *ym {
                continue;
            }
            if !b.voided && !b.has_id {
                summary.left_without_id += 1;
                continue;
            }
            let target = target_of
                .entry(bym)
                .or_insert_with(|| journal_path_for(journal_dir, bym.0, bym.1))
                .clone();
            removals.entry(path.clone()).or_default().push((b.start, b.end));
            incoming.entry(target.clone()).or_default().push((date, si, bi, block_text(&lines, b)));
            let key = (
                rel_string(path.strip_prefix(journal_dir).unwrap_or(path)),
                rel_string(target.strip_prefix(journal_dir).unwrap_or(&target)),
            );
            let e = pairs.entry(key).or_default();
            e.0 += 1;
            if b.voided {
                e.1 += 1;
            }
            summary.total += 1;
        }
    }
    summary.moves = pairs
        .into_iter()
        .map(|((from, to), (transactions, voided))| RefileMove { from, to, transactions, voided })
        .collect();

    // New texts: sources lose their misfiled blocks, targets gain them.
    let mut new_text: BTreeMap<PathBuf, String> = BTreeMap::new();
    for (path, _, text) in &texts {
        if let Some(r) = removals.get(path) {
            new_text.insert(path.clone(), remove_blocks(text, r));
        }
    }
    for (target, mut blocks) in incoming {
        blocks.sort_by_key(|a| (a.0, a.1, a.2));
        let base = match new_text.get(&target) {
            Some(t) => t.clone(),
            None => texts.iter().find(|(p, _, _)| *p == target).map(|(_, _, t)| t.clone()).unwrap_or_default(),
        };
        let ordered: Vec<(NaiveDate, String)> = blocks.into_iter().map(|(d, _, _, t)| (d, t)).collect();
        new_text.insert(target, insert_blocks(&base, &ordered));
    }

    let mut before: Vec<(PathBuf, Option<String>)> =
        texts.into_iter().map(|(p, _, t)| (p, Some(t))).collect();
    for p in new_text.keys() {
        if !before.iter().any(|(q, _)| q == p) {
            before.push((p.clone(), None));
        }
    }
    summary.files_changed = new_text.len();
    Ok(Planned { summary, before, writes: new_text.into_iter().collect() })
}

/// The invariants over a set of month journals' texts.
pub(crate) fn invariants(journal_dir: &Path, files: &[(PathBuf, String)]) -> Result<Invariants> {
    let mut ids = Vec::new();
    let mut transactions = 0;
    let mut totals: BTreeMap<String, Decimal> = BTreeMap::new();
    let mut voided = 0;
    for (path, text) in files {
        let rel = rel_string(path.strip_prefix(journal_dir).unwrap_or(path));
        let txs = parse_journal_str(text, &path.to_string_lossy(), &rel)?;
        for tx in &txs {
            transactions += 1;
            if text.contains(&format!("glean-id: {}", tx.id)) {
                ids.push(tx.id.to_string());
            }
            for p in &tx.postings {
                *totals.entry(p.account.clone()).or_default() += p.amount;
            }
        }
        voided += find_voided(text).len();
    }
    ids.sort();
    totals.retain(|_, v| !v.is_zero());
    Ok(Invariants { ids, transactions, totals, voided })
}

/// Invariants of the files as `before` describes them (absent files skipped).
pub(crate) fn invariants_before(journal_dir: &Path, before: &[(PathBuf, Option<String>)]) -> Result<Invariants> {
    let files: Vec<(PathBuf, String)> =
        before.iter().filter_map(|(p, t)| t.clone().map(|t| (p.clone(), t))).collect();
    invariants(journal_dir, &files)
}

/// Invariants of the files after `writes` are applied over `before`.
pub(crate) fn invariants_after(
    journal_dir: &Path,
    before: &[(PathBuf, Option<String>)],
    writes: &[(PathBuf, String)],
) -> Result<Invariants> {
    let files: Vec<(PathBuf, String)> = before
        .iter()
        .filter_map(|(p, t)| {
            let new = writes.iter().find(|(q, _)| q == p).map(|(_, t)| t.clone());
            new.or_else(|| t.clone()).map(|t| (p.clone(), t))
        })
        .collect();
    invariants(journal_dir, &files)
}

/// The refusal when the invariants differ.
pub(crate) fn mismatch(stage: &str) -> GleanError {
    GleanError::ValidationError(format!(
        "glean refile stopped: {stage} the transactions, totals or voided blocks did not match \
         what was there before. Every file was left as it was. Please report this."
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn month_of_reads_only_month_journals() {
        assert_eq!(month_of(Path::new("2025/01-january.journal")), Some((2025, 1)));
        assert_eq!(month_of(Path::new("2025/12-dec.journal")), Some((2025, 12)));
        assert_eq!(month_of(Path::new("2025/13-x.journal")), None);
        assert_eq!(month_of(Path::new("accounts.journal")), None);
        assert_eq!(month_of(Path::new("simple.journal")), None);
        assert_eq!(month_of(Path::new("2025/01-january.sync-conflict-1.journal")), None);
        assert_eq!(month_of(Path::new("x/2025/01-january.journal")), None);
    }

    #[test]
    fn a_preamble_comment_stays_but_a_glued_comment_moves() {
        let text = "; January's journal\n2025-02-01 * A\n    ; glean-id: x\n    a  $1\n    b\n\n; about B\n2025-01-05 * B\n    a  $1\n    b\n";
        let lines: Vec<&str> = text.split_inclusive('\n').collect();
        let b = blocks_of(&lines);
        assert_eq!(b.len(), 2);
        assert_eq!(b[0].start, 1, "the preamble is not the first block's");
        assert_eq!(b[1].start, 6, "the comment glued to B is B's");
        assert!(b[0].has_id && !b[1].has_id);
    }

    #[test]
    fn the_invariants_notice_a_lost_block_or_a_changed_amount() {
        let dir = Path::new("/d");
        let p = PathBuf::from("/d/2025/01-january.journal");
        let a = "2025-01-05 * A\n    ; glean-id: 00000000-0000-4000-a000-000000000001\n    x  $1\n    y\n";
        let b = "2025-01-06 * B\n    ; glean-id: 00000000-0000-4000-a000-000000000002\n    x  $2\n    y\n";
        let v = "; 2025-01-07 * V\n;     x  $3\n;     y\n";
        let full = invariants(dir, &[(p.clone(), format!("{a}\n{b}\n{v}"))]).unwrap();
        assert_ne!(full, invariants(dir, &[(p.clone(), format!("{a}\n{v}"))]).unwrap(), "a lost transaction");
        assert_ne!(full, invariants(dir, &[(p.clone(), format!("{a}\n{b}"))]).unwrap(), "a lost voided block");
        assert_ne!(full, invariants(dir, &[(p.clone(), format!("{a}\n{}\n{v}", b.replace("$2", "$5")))]).unwrap(), "a changed amount");
        assert_eq!(full, invariants(dir, &[(p, format!("{b}\n{a}\n{v}"))]).unwrap(), "order does not matter");
    }

    #[test]
    fn crlf_blocks_keep_their_bytes() {
        let text = "2025-02-01 * A\r\n    a  $1\r\n    b\r\n\r\n2025-01-05 * B\r\n    a  $1\r\n    b\r\n";
        let lines: Vec<&str> = text.split_inclusive('\n').collect();
        let b = blocks_of(&lines);
        assert_eq!(block_text(&lines, &b[0]), "2025-02-01 * A\r\n    a  $1\r\n    b\r\n");
        assert_eq!(remove_blocks(text, &[(b[0].start, b[0].end)]), "2025-01-05 * B\r\n    a  $1\r\n    b\r\n");
    }
}
