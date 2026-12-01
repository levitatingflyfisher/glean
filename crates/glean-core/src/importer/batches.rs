//! Import batch discovery and removal (`GL-09`).
//!
//! Import batches are derived directly from `; glean-import-batch:` metadata
//! on transactions in the journals (and cross-referenced with `.glean/undo/`
//! timestamps when available). There is no mutable `.glean/import_batches.jsonl`
//! sidecar that can drift on `refile`, directory moves, or `undo`.

use crate::error::Result;
use crate::index::LedgerIndex;
use crate::parser::cst::{self, apply_text_edits, JournalItem, TextEdit};
use crate::undo::UndoInfo;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashMap};
use std::path::Path;

/// Summary of an active import batch derived from the journals.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ImportBatchEntry {
    pub batch_id:      String,
    pub committed_at:  String,   // RFC 3339
    pub institution:   String,
    pub tx_count:      usize,
    pub source_file:   String,
    /// Journal paths relative to `journal_dir` and `/`-separated.
    pub journal_files: Vec<String>,
}

/// Normalize a journal file path to a `/`-separated path relative to `journal_dir`
/// when inside it, or the raw path otherwise.
pub fn relative_journal_path(journal_path: &Path, journal_dir: &Path) -> String {
    match journal_path.strip_prefix(journal_dir) {
        Ok(rel) => rel
            .components()
            .map(|c| c.as_os_str().to_string_lossy())
            .collect::<Vec<_>>()
            .join("/"),
        Err(_) => journal_path.to_string_lossy().into_owned(),
    }
}

/// Derive active import batches directly from `index` (live transactions carrying
/// `; glean-import-batch:`), ordered newest-first using active `.glean/undo/`
/// entries when present and falling back to latest transaction date.
pub fn derive_batches_from_index(
    index: &LedgerIndex,
    journal_dir: &Path,
    undo_history: &[UndoInfo],
    limit: usize,
) -> Vec<ImportBatchEntry> {
    if limit == 0 {
        return Vec::new();
    }

    // Active (non-undone) undo log entries give exact commit timestamps and
    // commit recency order (`undo_history` is newest-first).
    let mut undo_rank: HashMap<&str, (usize, &str)> = HashMap::new();
    for (rank, entry) in undo_history.iter().enumerate() {
        if entry.undone {
            continue;
        }
        if let Some(batch) = entry.import_batch.as_deref() {
            undo_rank.entry(batch).or_insert((rank, entry.at.as_str()));
        }
    }

    struct Acc {
        institution: String,
        source_file: String,
        tx_count: usize,
        files: BTreeSet<String>,
        latest_date: chrono::NaiveDate,
    }

    let mut grouped: HashMap<&str, Acc> = HashMap::new();
    for tx in &index.transactions {
        let Some(batch_id) = tx.import_batch.as_deref() else {
            continue;
        };
        let rel = relative_journal_path(Path::new(&tx.journal_file), journal_dir);
        let acc = grouped.entry(batch_id).or_insert_with(|| Acc {
            institution: tx.import_source.clone().unwrap_or_default(),
            source_file: tx.import_file.clone().unwrap_or_default(),
            tx_count: 0,
            files: BTreeSet::new(),
            latest_date: tx.date,
        });
        acc.tx_count += 1;
        acc.files.insert(rel);
        if tx.date > acc.latest_date {
            acc.latest_date = tx.date;
        }
        if acc.institution.is_empty() {
            if let Some(src) = &tx.import_source {
                acc.institution = src.clone();
            }
        }
        if acc.source_file.is_empty() {
            if let Some(file) = &tx.import_file {
                acc.source_file = file.clone();
            }
        }
    }

    let mut rows: Vec<(Option<usize>, chrono::NaiveDate, ImportBatchEntry)> = grouped
        .into_iter()
        .map(|(batch_id, acc)| {
            let (rank, committed_at) = match undo_rank.get(batch_id) {
                Some((r, at)) => (Some(*r), (*at).to_string()),
                None => (None, format!("{}T00:00:00Z", acc.latest_date.format("%Y-%m-%d"))),
            };
            (
                rank,
                acc.latest_date,
                ImportBatchEntry {
                    batch_id: batch_id.to_string(),
                    committed_at,
                    institution: acc.institution,
                    tx_count: acc.tx_count,
                    source_file: acc.source_file,
                    journal_files: acc.files.into_iter().collect(),
                },
            )
        })
        .collect();

    // Newest undo rank first; entries not in the undo log follow newest-date first.
    rows.sort_by(|a, b| match (a.0, b.0) {
        (Some(ra), Some(rb)) => ra.cmp(&rb),
        (Some(_), None) => std::cmp::Ordering::Less,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        (None, None) => b.1.cmp(&a.1).then_with(|| a.2.batch_id.cmp(&b.2.batch_id)),
    });

    rows.into_iter().take(limit).map(|(_, _, e)| e).collect()
}

/// Remove every transaction bearing `; glean-import-batch: <batch_id>` from
/// the given journal text (live or voided) via the single canonical Journal CST.
/// Returns `(new_text, removed_count)`.
pub fn strip_batch_from_journal_text(text: &str, batch_id: &str) -> (String, usize) {
    let Ok(doc) = cst::parse_document(text, "journal", "") else {
        return (text.to_string(), 0);
    };

    let n = doc.items.len();
    let mut drop_item = vec![false; n];
    let mut removed = 0usize;

    for (idx, item) in doc.items.iter().enumerate() {
        let matches = match item {
            JournalItem::Transaction(tx) => tx.import_batch.as_deref() == Some(batch_id),
            JournalItem::VoidedTransaction(v) => v.import_batch.as_deref() == Some(batch_id),
            _ => false,
        };
        if matches {
            removed += 1;
            drop_item[idx] = true;
            if idx + 1 < n && matches!(doc.items[idx + 1], JournalItem::BlankLine { .. }) {
                drop_item[idx + 1] = true;
            }
        }
    }

    if removed == 0 {
        return (text.to_string(), 0);
    }

    // If any removed block sat after the last surviving non-blank item (e.g.
    // an appended batch at EOF), also strip the separator blank line(s)
    // directly preceding that removed tail so EOF does not gain a trailing
    // blank line. Blank lines after an untouched trailing item stay intact.
    let last_surviving_content = (0..n).rfind(|&idx| {
        !drop_item[idx] && !matches!(doc.items[idx], JournalItem::BlankLine { .. })
    });
    let tail_start = last_surviving_content.map_or(0, |idx| idx + 1);
    let tail_has_removed = (tail_start..n).any(|idx| drop_item[idx]);
    if tail_has_removed {
        for (item, dropped) in doc.items[tail_start..].iter().zip(&mut drop_item[tail_start..]) {
            if matches!(item, JournalItem::BlankLine { .. }) {
                *dropped = true;
            }
        }
    }

    let mut edits: Vec<TextEdit> = Vec::new();
    let mut i = 0usize;
    while i < n {
        if !drop_item[i] {
            i += 1;
            continue;
        }
        let start = item_full_span(&doc.items[i]).start;
        let mut end = item_full_span(&doc.items[i]).end;
        i += 1;
        while i < n && drop_item[i] {
            end = item_full_span(&doc.items[i]).end;
            i += 1;
        }
        edits.push(TextEdit::new(start..end, String::new()));
    }

    match apply_text_edits(text, edits) {
        Ok(out) => (out, removed),
        Err(_) => (text.to_string(), 0),
    }
}

fn item_full_span(item: &JournalItem) -> &std::ops::Range<usize> {
    match item {
        JournalItem::Transaction(tx) => &tx.full_span,
        JournalItem::VoidedTransaction(v) => &v.full_span,
        JournalItem::AccountDirective { full_span, .. }
        | JournalItem::Comment { full_span, .. }
        | JournalItem::BlankLine { full_span, .. } => full_span,
    }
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

    #[test]
    fn strip_batch_at_eof_leaves_no_extra_trailing_blank_line() {
        let before = "\
2026-01-05 * Existing Market
    ; glean-id: 00000000-0000-4000-a000-000000000001
    expenses:food  $10.00
    assets:checking  -$10.00
";
        let with_batch = format!(
            "{before}\n\
2026-01-06 ! Imported One
    ; glean-id: 00000000-0000-4000-a000-000000000002
    ; glean-import-batch: batch-eof
    expenses:food  $20.00
    assets:checking  -$20.00

2026-01-07 ! Imported Two
    ; glean-id: 00000000-0000-4000-a000-000000000003
    ; glean-import-batch: batch-eof
    expenses:food  $30.00
    assets:checking  -$30.00

"
        );
        let (out, removed) = strip_batch_from_journal_text(&with_batch, "batch-eof");
        assert_eq!(removed, 2);
        assert_eq!(
            out, before,
            "removing a trailing batch must not leave an extra blank line at EOF; got:\n{out:?}"
        );
    }

    #[test]
    fn strip_batch_in_middle_preserves_separator_between_neighbors() {
        let text = "\
2026-01-05 * First
    ; glean-id: 00000000-0000-4000-a000-000000000001
    expenses:food  $10.00
    assets:checking  -$10.00

2026-01-06 ! Middle Batch
    ; glean-id: 00000000-0000-4000-a000-000000000002
    ; glean-import-batch: batch-mid
    expenses:food  $20.00
    assets:checking  -$20.00

2026-01-07 * Third
    ; glean-id: 00000000-0000-4000-a000-000000000003
    expenses:food  $30.00
    assets:checking  -$30.00
";
        let expected = "\
2026-01-05 * First
    ; glean-id: 00000000-0000-4000-a000-000000000001
    expenses:food  $10.00
    assets:checking  -$10.00

2026-01-07 * Third
    ; glean-id: 00000000-0000-4000-a000-000000000003
    expenses:food  $30.00
    assets:checking  -$30.00
";
        let (out, removed) = strip_batch_from_journal_text(text, "batch-mid");
        assert_eq!(removed, 1);
        assert_eq!(out, expected);
    }
}
