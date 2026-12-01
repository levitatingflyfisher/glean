//! Void: mark one of two statement copies of the same movement as redundant.
//! Spec: docs/superpowers/specs/2026-09-07-void-and-rules-design.md.

use crate::{
    db::queries::get_journal_file,
    error::{GleanError, Result},
    journal_rewriter::{add_void_marker, find_voided, unvoid_transaction, void_transaction},
    parser::journal::parse_journal_str,
    store::{collect_journal_files, GleanStore, JournalEdit},
};
use chrono::NaiveDate;
use rusqlite::params;
use rust_decimal::Decimal;
use serde::Serialize;
use std::path::{Path, PathBuf};
use uuid::Uuid;

#[derive(Debug, Clone, Serialize)]
pub struct VoidedTx {
    pub id: Uuid,
    pub date: NaiveDate,
    pub payee: String,
    /// The positive-side amount, when the block still parses.
    pub amount: Option<Decimal>,
    pub reason: Option<String>,
    pub marker_date: Option<NaiveDate>,
    /// Voided by hand before markers existed. `migrate_void_markers` fixes it.
    pub legacy: bool,
    pub journal_file: String,
    /// 1-based line of the commented header.
    pub line: u32,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct VoidSummary {
    pub voided: usize,
    pub skipped_reviewed: Vec<Uuid>,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct MigrateSummary {
    pub legacy_found: usize,
    pub marked: usize,
    pub files: Vec<String>,
}

pub const MIGRATED_REASON: &str = "duplicate (migrated)";

fn today() -> NaiveDate { chrono::Local::now().date_naive() }

impl GleanStore {
    fn is_reviewed(&self, id: Uuid) -> Result<bool> {
        let r: i64 = self.conn().query_row(
            "SELECT reviewed FROM transactions WHERE id = ?1",
            params![id.to_string()],
            |row| row.get(0),
        )?;
        Ok(r != 0)
    }

    /// Which journal holds `id`, refusing a reviewed transaction unless `force`.
    fn void_target(&self, id: Uuid, force: bool) -> Result<String> {
        let journal = get_journal_file(self.conn(), id)?;
        if !force && self.is_reviewed(id)? {
            return Err(GleanError::ValidationError(format!(
                "transaction {id} is reviewed; pass --force to void it anyway"
            )));
        }
        Ok(journal)
    }

    pub fn void_transaction(&mut self, id: Uuid, reason: &str, force: bool) -> Result<()> {
        let tx = self.tx_label(id);
        self.recorded(|s| {
            let journal = s.void_target(id, force)?;
            let (reason, jf, date) = (reason.to_string(), journal.clone(), today());
            s.rewrite_journal(Path::new(&journal), move |text| {
                void_transaction(text, id, date, &reason, &jf)
            })?;
            s.rebuild_cache()
        }, move |_| format!("Voided {tx}"))
    }

    /// One rewrite per file: every transform runs before any write; writes then
    /// land per file (see `rewrite_journals_locked`). Reviewed ids are skipped
    /// and reported, not refused — a bulk call is a preview the user already read.
    pub fn void_many(&mut self, ids: &[Uuid], reason: &str, force: bool) -> Result<VoidSummary> {
        self.recorded(|s| {
            let mut seen = std::collections::HashSet::new();
            let mut summary = VoidSummary::default();
            let mut edits: Vec<JournalEdit> = Vec::new();
            let date = today();
            for &id in ids.iter().filter(|id| seen.insert(**id)) {
                let journal = get_journal_file(s.conn(), id)?;
                if !force && s.is_reviewed(id)? {
                    summary.skipped_reviewed.push(id);
                    continue;
                }
                let (reason, jf) = (reason.to_string(), journal.clone());
                edits.push(JournalEdit::new(&journal).then(move |text| {
                    void_transaction(text, id, date, &reason, &jf)
                }));
                summary.voided += 1;
            }
            if !edits.is_empty() {
                s.rewrite_journals(edits)?;
                s.rebuild_cache()?;
            }
            Ok(summary)
        }, move |r: Option<&VoidSummary>| { let n = r.map(|s| s.voided).unwrap_or(0); format!("Voided {n} transaction{}", crate::store::plural(n)) })
    }

    /// The voided block is not in the cache, so the file is found by scanning.
    fn voided_location(&self, id: Uuid) -> Result<PathBuf> {
        for path in collect_journal_files(self.journal_dir_path()) {
            let text = std::fs::read_to_string(&path)?;
            if find_voided(&text).iter().any(|b| b.id == Some(id)) {
                return Ok(path);
            }
        }
        Err(GleanError::NotFound(format!("voided transaction {id} not found in any journal")))
    }

    pub fn unvoid_transaction(&mut self, id: Uuid) -> Result<()> {
        self.unvoid_many(&[id]).map(|_| ())
    }

    /// Restore every id, or none. Each id is located before anything is
    /// written, and the transforms compose in memory through
    /// `rewrite_journals` (one read and one write per file), so an unknown or
    /// not-voided id anywhere in the list fails the call with the journals
    /// untouched. Unvoiding one id at a time let `glean unvoid A B` restore A
    /// and then fail on B — reporting failure after the journal had changed.
    ///
    /// A repeated id is restored once. Returns how many were restored.
    pub fn unvoid_many(&mut self, ids: &[Uuid]) -> Result<usize> {
        self.recorded(|s| {
            let mut seen = std::collections::HashSet::new();
            let mut edits: Vec<JournalEdit> = Vec::new();
            for &id in ids.iter().filter(|id| seen.insert(**id)) {
                let path = match s.voided_location(id) {
                    Ok(p) => p,
                    // A live id is not "not found": say what is actually wrong.
                    Err(GleanError::NotFound(_)) if get_journal_file(s.conn(), id).is_ok() => {
                        return Err(GleanError::ValidationError(format!("transaction {id} is not voided")));
                    }
                    Err(e) => return Err(e),
                };
                let jf = path.to_string_lossy().to_string();
                // Parse the restored text before it can land: a block voided by an
                // older glean may hold a line the parser now refuses (a one-space
                // posting, `a498788`), and writing it would fail the cache rebuild
                // *after* the journal changed. The parse error names the line.
                edits.push(JournalEdit::new(&path).then(move |text| {
                    let out = unvoid_transaction(text, id, &jf)?;
                    match parse_journal_str(&out, &jf, &jf) {
                        Ok(_) => Ok(out),
                        // Report the line as it stands on disk: restoring dropped
                        // the marker line above the block, and the only line that
                        // can fail here is inside the block, below it.
                        Err(GleanError::ParseError { file, line, message }) => {
                            let shift = text.lines().count().saturating_sub(out.lines().count()) as u32;
                            Err(GleanError::ParseError {
                                file,
                                line: line + shift,
                                message: format!(
                                    "cannot restore voided transaction {id}: {message} \
                                     (fix the commented-out line, then unvoid again)"
                                ),
                            })
                        }
                        Err(e) => Err(e),
                    }
                }));
            }
            let restored = edits.len();
            if restored > 0 {
                s.rewrite_journals(edits)?;
                s.rebuild_cache()?;
            }
            Ok(restored)
        }, move |r: Option<&usize>| { let n = r.copied().unwrap_or(0); format!("Restored {n} voided transaction{}", crate::store::plural(n)) })
    }

    pub fn list_voided(&self) -> Result<Vec<VoidedTx>> {
        let mut out = Vec::new();
        let mut files = collect_journal_files(self.journal_dir_path());
        files.sort();
        for path in files {
            let text = std::fs::read_to_string(&path)?;
            let jf = path.to_string_lossy().to_string();
            for block in find_voided(&text) {
                let Some(id) = block.id else { continue };
                let parsed = parse_journal_str(&block.text, &jf, &jf).ok().and_then(|v| v.into_iter().next());
                let header = block.text.lines().next().unwrap_or("");
                let (date_tok, rest) = crate::parser::journal::split_first_token(header);
                let date = parsed.as_ref().map(|t| t.date)
                    .or_else(|| NaiveDate::parse_from_str(date_tok, "%Y-%m-%d").ok())
                    .unwrap_or_else(today);
                let payee = parsed.as_ref().map(|t| t.payee.clone()).unwrap_or_else(|| {
                    let (_flag, payee) = crate::parser::journal::split_first_token(rest);
                    payee.trim().to_string()
                });
                let amount = parsed.as_ref().map(|t| {
                    t.postings.iter().filter(|p| p.amount > Decimal::ZERO).map(|p| p.amount).sum()
                });
                out.push(VoidedTx {
                    id,
                    date,
                    payee,
                    amount,
                    reason: block.marker.as_ref().map(|m| m.reason.clone()),
                    marker_date: block.marker.as_ref().map(|m| m.date),
                    legacy: !block.marker_present,
                    journal_file: jf.clone(),
                    line: (block.header_line + 1) as u32,
                });
            }
        }
        Ok(out)
    }

    pub fn migrate_void_markers(&mut self, dry_run: bool) -> Result<MigrateSummary> {
        self.recorded(|s| {
            let mut summary = MigrateSummary::default();
            let mut edits: Vec<JournalEdit> = Vec::new();
            let date = today();
            let mut files = collect_journal_files(s.journal_dir_path());
            files.sort();
            for path in files {
                let text = std::fs::read_to_string(&path)?;
                let legacy: Vec<Uuid> = find_voided(&text).into_iter()
                    .filter(|b| !b.marker_present)
                    .filter_map(|b| b.id)
                    .collect();
                if legacy.is_empty() { continue; }
                summary.legacy_found += legacy.len();
                summary.files.push(path.to_string_lossy().to_string());
                if dry_run { continue; }
                let jf = path.to_string_lossy().to_string();
                let mut edit = JournalEdit::new(&path);
                for id in legacy {
                    let jf = jf.clone();
                    edit = edit.then(move |t| add_void_marker(t, id, date, MIGRATED_REASON, &jf));
                    summary.marked += 1;
                }
                edits.push(edit);
            }
            if !edits.is_empty() {
                s.rewrite_journals(edits)?;
            }
            Ok(summary)
        }, move |r: Option<&MigrateSummary>| format!("Marked {} legacy void{}", r.map(|s| s.marked).unwrap_or(0), crate::store::plural(r.map(|s| s.marked).unwrap_or(0))))
    }
}
