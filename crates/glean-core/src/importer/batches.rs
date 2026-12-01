//! Import batch sidecar tracking for undo.
//!
//! After every `import_commit`, a line is appended to
//! `<journal_dir>/.glean/import_batches.jsonl` recording the set of
//! journal files touched, the batch UUID, and metadata needed to undo
//! the import later. Format:
//!
//! ```jsonl
//! {"batch_id":"...","committed_at":"2026-04-18T12:34:56Z","institution":"chase-checking","tx_count":27,"source_file":"/abs/path.csv","journal_files":["2026/04-april.journal"]}
//! ```
//!
//! The file is append-only. Undo removes the entry by rewriting the
//! file with the matching line filtered out.

use crate::error::{GleanError, Result};
use crate::journal_rewriter::{is_header_line, strip_void_prefix, VOID_MARKER};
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
    /// Journal paths **relative to the journal dir**, so the record survives
    /// the directory being moved, renamed or restored (report `B:B-24`), and
    /// always **`/`-separated** so it survives being read on a different
    /// platform than it was written on. `undo_import_batch` resolves them
    /// against `GleanStore::journal_dir`; absolute paths written by older
    /// versions still resolve.
    pub journal_files: Vec<String>,
}

/// Returns `<journal_dir>/.glean/import_batches.jsonl`.
pub fn sidecar_path(journal_dir: &Path) -> PathBuf {
    journal_dir.join(".glean").join("import_batches.jsonl")
}

/// Append one batch entry to the sidecar (creates the `.glean/` dir and
/// the file if missing).
///
/// Not best-effort: `import_commit_full` calls this *before* it writes the
/// journal and propagates the error (report `B:B-07`). The sidecar is what
/// `undo_import_batch` looks the batch up by, so an import whose sidecar entry
/// cannot be written is an import that cannot be undone — better refused than
/// silently unrecoverable.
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
/// the given journal text — a live one, or one since voided. Returns
/// `(new_text, removed_count)`.
///
/// A block starts at a live header (`is_header_line`) or a voided header (a
/// `;`-prefixed line whose stripped form is a header line); a voided
/// header's marker line, if the line directly above it is one, is part of
/// the block and goes with it. From there the two block shapes end
/// differently — a live block's contiguous run of indented, non-blank lines
/// (matching `journal_rewriter::live_block_end`), a voided block's
/// contiguous run of `;`-prefixed lines whose stripped form is indented and
/// non-blank (matching `journal_rewriter::voided_block_end`) — because a
/// column-0 line that ends one, such as an `account` directive or a
/// trailing hand comment, does not always end the other the same way.
pub fn strip_batch_from_journal_text(text: &str, batch_id: &str) -> (String, usize) {
    let needle = format!("; glean-import-batch: {}", batch_id);
    let lines: Vec<&str> = text.lines().collect();
    let mut out: Vec<&str> = Vec::with_capacity(lines.len());
    let mut removed = 0usize;
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i];
        let is_voided = line.starts_with(';') && is_header_line(strip_void_prefix(line));
        if !is_header_line(line) && !is_voided {
            out.push(line);
            i += 1;
            continue;
        }
        // A voided block's marker sits on the line already pushed to `out`;
        // if this block turns out to match, that marker is popped with it.
        let has_marker = is_voided && out.last().is_some_and(|l| l.starts_with(VOID_MARKER));

        let mut j = i + 1;
        if is_voided {
            while j < lines.len() {
                let l = lines[j];
                if !l.starts_with(';') { break; }
                let stripped = strip_void_prefix(l);
                if stripped.trim().is_empty() { break; }
                if !(stripped.starts_with(' ') || stripped.starts_with('\t')) { break; }
                j += 1;
            }
        } else {
            while j < lines.len()
                && (lines[j].starts_with(' ') || lines[j].starts_with('\t'))
                && !lines[j].trim().is_empty()
            {
                j += 1;
            }
        }

        let block = &lines[i..j];
        // `strip_void_prefix` on a live line (never `;`-prefixed) returns it
        // unchanged, so this one check works for both block shapes: the
        // needle is matched against the line's content, not its comment mark.
        let matches = block.iter().any(|l| strip_void_prefix(l).contains(&needle));
        if matches {
            removed += 1;
            if has_marker { out.pop(); }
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

/// Restore every deposit a paystub in `batch_id` voided: the voided blocks
/// whose `glean-void` marker names the batch (see
/// `importer::paystub::ledger::void_reason`). Returns `(new_text, restored)`;
/// text with no such block comes back unchanged.
pub fn unvoid_batch_deposits(text: &str, batch_id: &str, journal_path: &str) -> Result<(String, usize)> {
    let needle = crate::importer::paystub::ledger::batch_marker_needle(batch_id);
    let ids: Vec<uuid::Uuid> = crate::journal_rewriter::find_voided(text)
        .into_iter()
        .filter(|b| b.marker.as_ref().is_some_and(|m| m.reason.contains(&needle)))
        .filter_map(|b| b.id)
        .collect();
    let mut out = text.to_string();
    for id in &ids {
        out = crate::journal_rewriter::unvoid_transaction(&out, *id, journal_path)?;
    }
    Ok((out, ids.len()))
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

    #[test]
    fn strip_batch_removes_a_voided_block_and_its_marker() {
        let text = "\
; glean-void: 2026-09-07 duplicate
; 2026-03-05 ! Costco
;     ; glean-id: 00000000-0000-4000-a000-000000000001
;     ; glean-import-batch: batch-1
;     expenses:uncategorized   $1.00
;     liabilities:credit:amex  -$1.00

2026-03-06 ! Keep Me
    ; glean-id: 00000000-0000-4000-a000-000000000002
    ; glean-import-batch: batch-2
    expenses:uncategorized   $2.00
    liabilities:credit:amex  -$2.00
";
        let (out, removed) = strip_batch_from_journal_text(text, "batch-1");
        assert_eq!(removed, 1);
        assert!(!out.contains("glean-void"), "marker must go with the block:\n{out}");
        assert!(!out.contains("Costco"));
        assert!(out.starts_with("2026-03-06 ! Keep Me\n"), "got:\n{out}");
    }

    #[test]
    fn strip_batch_leaves_an_adjoining_account_directive_alone() {
        // A batch transaction immediately followed (NO blank line) by an
        // `account` directive and its own indented metadata line. The block
        // being stripped is only the header's contiguous run of indented
        // lines — the directive is column-0 and must stay untouched.
        let text = "\
2026-03-06 ! Batch Tx
    ; glean-id: 00000000-0000-4000-a000-000000000002
    ; glean-import-batch: batch-1
    expenses:uncategorized   $2.00
    liabilities:credit:amex  -$2.00
account expenses:groceries
    ; glean-type: expense
";
        let (out, removed) = strip_batch_from_journal_text(text, "batch-1");
        assert_eq!(removed, 1);
        assert!(!out.contains("Batch Tx"));
        assert_eq!(
            out, "account expenses:groceries\n    ; glean-type: expense\n",
            "both directive lines must survive intact; got:\n{out}"
        );
    }
}
