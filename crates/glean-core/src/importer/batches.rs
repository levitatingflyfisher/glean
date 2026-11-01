//! Import batch sidecar tracking for undo.
//!
//! After every `import_commit`, a line is appended to
//! `<journal_dir>/.glean/import_batches.jsonl` recording the set of
//! journal files touched, the batch UUID, and metadata needed to undo
//! the import later. Format:
//!
//! ```jsonl
//! {"batch_id":"...","committed_at":"2026-04-18T12:34:56Z","institution":"chase-checking","tx_count":27,"source_file":"/abs/path.csv","journal_files":["/abs/2026/04-april.journal"]}
//! ```
//!
//! The file is append-only. Undo removes the entry by rewriting the
//! file with the matching line filtered out.

use crate::error::{GleanError, Result};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// One entry in the sidecar `.glean/import_batches.jsonl` file.
/// Mirrors the public `ImportBatch` struct but lives in the core engine.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ImportBatchEntry {
    pub batch_id:      String,
    pub committed_at:  String,   // RFC 3339
    pub institution:   String,
    pub tx_count:      usize,
    pub source_file:   String,
    pub journal_files: Vec<String>,
}

/// Returns `<journal_dir>/.glean/import_batches.jsonl`.
pub fn sidecar_path(journal_dir: &Path) -> PathBuf {
    journal_dir.join(".glean").join("import_batches.jsonl")
}

/// Append one batch entry to the sidecar (creates the `.glean/` dir and
/// the file if missing). Best-effort: callers should not abort a commit
/// on sidecar write failure — the batch tag on each transaction is the
/// authoritative record and the UI can fall back to a journal scan.
pub fn append_entry(journal_dir: &Path, entry: &ImportBatchEntry) -> Result<()> {
    let path = sidecar_path(journal_dir);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let line = serde_json::to_string(entry)
        .map_err(|e| GleanError::ConfigError(format!("failed to serialize import batch: {e}")))?;
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)?;
    use std::io::Write;
    file.write_all(line.as_bytes())?;
    file.write_all(b"\n")?;
    Ok(())
}

/// Read every batch entry from the sidecar. Missing file → empty vec.
/// Corrupt lines are skipped (the sidecar is a cache, not a source of truth).
pub fn read_all(journal_dir: &Path) -> Result<Vec<ImportBatchEntry>> {
    let path = sidecar_path(journal_dir);
    if !path.exists() {
        return Ok(Vec::new());
    }
    let text = std::fs::read_to_string(&path)?;
    let mut entries = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() { continue; }
        if let Ok(entry) = serde_json::from_str::<ImportBatchEntry>(line) {
            entries.push(entry);
        }
        // Corrupt lines are silently skipped — sidecar is a derivable cache
    }
    Ok(entries)
}

/// Return the most recent `limit` entries (last-written first).
pub fn read_recent(journal_dir: &Path, limit: usize) -> Result<Vec<ImportBatchEntry>> {
    let mut all = read_all(journal_dir)?;
    all.reverse(); // newest first
    all.truncate(limit);
    Ok(all)
}

/// Remove the entry with the given batch_id (rewrites the whole sidecar).
/// No-op if no matching entry.
pub fn remove_entry(journal_dir: &Path, batch_id: &str) -> Result<()> {
    let path = sidecar_path(journal_dir);
    if !path.exists() { return Ok(()); }
    let entries = read_all(journal_dir)?;
    let remaining: Vec<&ImportBatchEntry> = entries.iter()
        .filter(|e| e.batch_id != batch_id)
        .collect();
    // Atomic rewrite via tmp-file then rename.
    let tmp = path.with_extension("jsonl.tmp");
    {
        let mut f = std::fs::File::create(&tmp)?;
        use std::io::Write;
        for entry in &remaining {
            let line = serde_json::to_string(entry)
                .map_err(|e| GleanError::ConfigError(format!("failed to serialize import batch: {e}")))?;
            f.write_all(line.as_bytes())?;
            f.write_all(b"\n")?;
        }
        f.sync_all()?;
    }
    std::fs::rename(&tmp, &path)?;
    Ok(())
}

/// Find one entry by id, if present.
pub fn find_entry(journal_dir: &Path, batch_id: &str) -> Result<Option<ImportBatchEntry>> {
    Ok(read_all(journal_dir)?.into_iter().find(|e| e.batch_id == batch_id))
}

/// Remove every transaction bearing `; glean-import-batch: <batch_id>` from
/// the given journal text. Returns `(new_text, removed_count)`.
///
/// A transaction block is delimited by the header line (non-indented line
/// starting with `YYYY-MM-DD`) and ends at the next blank line or EOF. If
/// any line in the block contains the batch tag, the whole block plus the
/// trailing blank line are dropped.
/// True if `line` is a transaction header (`YYYY-MM-DD …`): a non-indented,
/// non-comment, non-`account` line whose 5th and 8th bytes are the date dashes.
fn is_header_line(line: &str) -> bool {
    let trimmed = line.trim_start();
    !line.starts_with(' ')
        && !line.starts_with('\t')
        && !line.is_empty()
        && !trimmed.starts_with(';')
        && !trimmed.starts_with("account ")
        && line.len() >= 10
        && line.as_bytes()[4] == b'-'
        && line.as_bytes()[7] == b'-'
}

pub fn strip_batch_from_journal_text(text: &str, batch_id: &str) -> (String, usize) {
    let needle = format!("; glean-import-batch: {}", batch_id);
    let lines: Vec<&str> = text.lines().collect();
    let mut out: Vec<&str> = Vec::with_capacity(lines.len());
    let mut removed = 0usize;
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i];
        if !is_header_line(line) {
            out.push(line);
            i += 1;
            continue;
        }
        // Find the end of this block: the next blank line, the next transaction
        // header, or EOF. hledger allows back-to-back transactions with no blank
        // line, so a header must also terminate the block — otherwise an
        // adjacent non-batch transaction is swallowed and deleted with it.
        let mut j = i + 1;
        while j < lines.len()
            && !lines[j].trim().is_empty()
            && !is_header_line(lines[j])
        {
            j += 1;
        }
        let block = &lines[i..j];
        let matches = block.iter().any(|l| l.contains(&needle));
        if matches {
            removed += 1;
            // Consume a single trailing blank separator if present; a header or
            // EOF is left for the next iteration to handle.
            i = if j < lines.len() && lines[j].trim().is_empty() {
                j + 1
            } else {
                j
            };
        } else {
            for l in block {
                out.push(l);
            }
            if j < lines.len() && lines[j].trim().is_empty() {
                out.push(lines[j]);
                i = j + 1;
            } else {
                i = j;
            }
        }
    }
    let mut joined = out.join("\n");
    if text.ends_with('\n') && !joined.ends_with('\n') {
        joined.push('\n');
    }
    (joined, removed)
}

#[cfg(test)]
mod strip_tests {
    use super::*;

    #[test]
    fn strip_batch_keeps_adjacent_non_batch_transaction_without_blank_line() {
        // A hand-written transaction immediately followed (NO blank line) by an
        // appended batch transaction. hledger allows back-to-back transactions.
        let text = "\
2026-01-05 Hand groceries
    expenses:food  $10.00
    assets:checking  $-10.00
2026-01-06 * Imported
    ; glean-import-batch: BATCH1
    expenses:food  $20.00
    assets:checking  $-20.00
";
        let (out, removed) = strip_batch_from_journal_text(text, "BATCH1");
        assert_eq!(removed, 1, "exactly the batch transaction is removed");
        assert!(
            out.contains("Hand groceries"),
            "the adjacent hand-written transaction must survive; got:\n{out}"
        );
        assert!(
            !out.contains("BATCH1") && !out.contains("Imported"),
            "the batch transaction must be gone; got:\n{out}"
        );
    }
}
