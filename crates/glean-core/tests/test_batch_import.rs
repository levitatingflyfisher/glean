//! A batch import — several files, or a folder — is one statement set, and a
//! row that two of its files both carry is one transaction, not two.
//!
//! Found by the Go differential port (glean-go
//! `docs/plans/reports/oct-2026c-mirror.md`, "Rust bugs found" 1): every
//! file's preview was built against the ledger as it stood before the batch,
//! and `import_commit_many` committed them all without looking again, so a
//! re-download sitting next to the original (`statement (1).csv`) booked the
//! whole statement twice. Dedup across the batch must use the same
//! occurrence-aware rule as against the ledger: a genuine repeat inside one
//! file still imports, and a row already claimed as a duplicate stays claimed.

use glean_core::store::GleanStore;
use std::fs;
use std::path::PathBuf;

const TOML: &str = "[sync]\njournal_dir = \".\"\ncache_path = \":memory:\"\n\n\
                    [import.accounts]\n\"chase-checking\" = \"assets:checking:main\"\n";

const HEADER: &str = "Details,Posting Date,Description,Amount,Type,Balance,Check or Slip #\n";

/// Three rows: a deposit and two charges, all in March 2026.
fn statement() -> String {
    format!(
        "{HEADER}\
         CREDIT,03/01/2026,PAYROLL DIRECT DEPOSIT,5000.00,ACH_CREDIT,5000.00,\n\
         DEBIT,03/05/2026,CORNER GROCERY,-125.00,DEBIT_CARD,4875.00,\n\
         DEBIT,03/15/2026,AMAZON PRIME,-50.00,ACH_DEBIT,4825.00,\n"
    )
}

/// Two identical fares on one day — a genuine repeat, both real.
fn two_fares() -> String {
    format!(
        "{HEADER}\
         DEBIT,03/10/2026,TRANSIT FARE,-5.00,DEBIT_CARD,100.00,\n\
         DEBIT,03/10/2026,TRANSIT FARE,-5.00,DEBIT_CARD,95.00,\n"
    )
}

struct Ledger {
    tmp: tempfile::TempDir,
}

impl Ledger {
    fn new() -> Self {
        let tmp = tempfile::tempdir().unwrap();
        fs::create_dir_all(tmp.path().join("data")).unwrap();
        fs::create_dir_all(tmp.path().join("inbox")).unwrap();
        fs::write(tmp.path().join("data/glean.toml"), TOML).unwrap();
        Self { tmp }
    }
    fn data(&self) -> PathBuf { self.tmp.path().join("data") }
    fn inbox(&self, name: &str, body: &str) -> PathBuf {
        let p = self.tmp.path().join("inbox").join(name);
        fs::write(&p, body).unwrap();
        p
    }
    fn journal(&self, rel: &str, body: &str) {
        let p = self.data().join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, body).unwrap();
    }
    fn store(&self) -> GleanStore { GleanStore::from_dir(&self.data()).unwrap() }
    /// Transactions in the journals, counted from the files themselves.
    fn written(&self) -> usize {
        walkdir::WalkDir::new(self.data()).into_iter().flatten()
            .filter(|e| e.path().extension().is_some_and(|x| x == "journal"))
            .map(|e| fs::read_to_string(e.path()).unwrap().matches("; glean-id:").count())
            .sum()
    }
}

// ── commit time: the store re-checks each file against what the batch wrote ──

#[test]
fn two_copies_of_one_statement_committed_together_book_it_once() {
    let l = Ledger::new();
    let a = l.inbox("statement.csv", &statement());
    let b = l.inbox("statement (1).csv", &statement());
    let mut store = l.store();
    // Previewed one by one, both look new: neither is in the ledger yet.
    let previews = vec![store.import_preview(&a).unwrap(), store.import_preview(&b).unwrap()];
    assert_eq!(previews[1].new_transactions.len(), 3);

    let out = store.import_commit_many(&previews).unwrap();
    assert!(out.iter().all(|o| o.error.is_none()), "{:?}", out.iter().map(|o| &o.error).collect::<Vec<_>>());
    assert_eq!(out[0].result.imported_count, 3);
    assert_eq!((out[1].result.imported_count, out[1].result.duplicate_count), (0, 3),
        "the second copy's rows are duplicates of the first's");
    assert_eq!(l.written(), 3, "the statement is booked once");
    assert_eq!(store.export_transactions(None, None).unwrap().len(), 3);
}

#[test]
fn the_recheck_does_not_free_a_row_the_preview_already_claimed() {
    // The ledger holds one fare; the statement has two. The preview pairs
    // one with the ledger's and calls the other new — the re-check must keep
    // that pairing, or it matches the new fare to the same ledger row and
    // drops a real charge.
    let l = Ledger::new();
    l.journal("2026/03-march.journal", "2026-03-10 * TRANSIT FARE\n    ; glean-id: 10000000-0000-4000-8000-000000000001\n    assets:checking:main  $-5.00\n    expenses:uncategorized  $5.00\n"); // made-up amount
    let csv = l.inbox("fares.csv", &two_fares());
    let mut store = l.store();
    let p = store.import_preview(&csv).unwrap();
    assert_eq!((p.new_transactions.len(), p.duplicates.len()), (1, 1));

    let out = store.import_commit_many(&[p]).unwrap();
    assert!(out[0].error.is_none(), "{:?}", out[0].error);
    assert_eq!(out[0].result.imported_count, 1);
    assert_eq!(l.written(), 2);
}

#[test]
fn a_genuine_repeat_in_two_copies_of_one_statement_books_twice_not_four_times() {
    let l = Ledger::new();
    let a = l.inbox("a.csv", &two_fares());
    let b = l.inbox("b.csv", &two_fares());
    let mut store = l.store();
    let previews = vec![store.import_preview(&a).unwrap(), store.import_preview(&b).unwrap()];
    let out = store.import_commit_many(&previews).unwrap();
    assert_eq!(out.iter().map(|o| o.result.imported_count).collect::<Vec<_>>(), vec![2, 0]);
    assert_eq!(l.written(), 2, "two fares, once each");
}

#[test]
fn a_later_file_that_overlaps_an_earlier_one_imports_only_its_new_rows() {
    let l = Ledger::new();
    let a = l.inbox("feb-mar.csv", &statement());
    let mut longer = statement();
    longer.push_str("DEBIT,03/20/2026,HARDWARE STORE,-12.00,DEBIT_CARD,4810.57,\n"); // made-up amount
    let b = l.inbox("mar.csv", &longer);
    let mut store = l.store();
    let previews = vec![store.import_preview(&a).unwrap(), store.import_preview(&b).unwrap()];
    let out = store.import_commit_many(&previews).unwrap();
    assert_eq!((out[1].result.imported_count, out[1].result.duplicate_count), (1, 3));
    assert_eq!(l.written(), 4);
}

// ── preview time: what the batch will do is what the batch says ─────────────

#[test]
fn a_batch_preview_shows_the_second_copy_as_duplicates() {
    let l = Ledger::new();
    let a = l.inbox("statement.csv", &statement());
    let b = l.inbox("statement (1).csv", &statement());
    let store = l.store();
    let previews: Vec<_> = store.import_preview_batch(&[a.clone(), b])
        .unwrap().into_iter().map(Result::unwrap).collect();
    assert_eq!((previews[0].new_transactions.len(), previews[0].duplicates.len()), (3, 0));
    assert_eq!((previews[1].new_transactions.len(), previews[1].duplicates.len()), (0, 3));
    assert!(previews[1].journal_paths.is_empty() && previews[1].statement_dest.is_none(),
        "a file with nothing new names nothing to write");

    // The preview wrote nothing — not to the journals, and not to the cache.
    assert_eq!(l.written(), 0);
    assert!(store.export_transactions(None, None).unwrap().is_empty());
    assert_eq!(store.import_preview(&a).unwrap().new_transactions.len(), 3);
}

#[test]
fn a_batch_preview_keeps_a_genuine_repeat() {
    let l = Ledger::new();
    let a = l.inbox("a.csv", &two_fares());
    let b = l.inbox("b.csv", &two_fares());
    let mut store = l.store();
    let previews: Vec<_> = store.import_preview_batch(&[a, b])
        .unwrap().into_iter().map(Result::unwrap).collect();
    assert_eq!(previews.iter().map(|p| p.new_transactions.len()).collect::<Vec<_>>(), vec![2, 0]);
    // And committing exactly what was previewed books exactly that.
    let out = store.import_commit_many(&previews).unwrap();
    assert_eq!(out.iter().map(|o| o.result.imported_count).collect::<Vec<_>>(), vec![2, 0]);
    assert_eq!(l.written(), 2);
}

#[test]
fn a_file_that_cannot_be_read_does_not_stop_the_batch_preview() {
    let l = Ledger::new();
    let bad = l.inbox("junk.csv", "not,a,bank\n1,2,3\n");
    let good = l.inbox("statement.csv", &statement());
    let store = l.store();
    let out = store.import_preview_batch(&[bad, good]).unwrap();
    assert!(out[0].is_err());
    assert_eq!(out[1].as_ref().unwrap().new_transactions.len(), 3);
}

#[test]
fn the_folder_preview_dedupes_across_its_files_too() {
    // The desktop app's folder import previews through `import_folder`.
    let l = Ledger::new();
    l.inbox("statement.csv", &statement());
    l.inbox("statement (1).csv", &statement());
    let mut store = l.store();
    let folder = store.import_folder(&l.tmp.path().join("inbox")).unwrap();
    assert_eq!((folder.total_new, folder.total_duplicates), (3, 3));
    let out = store.import_commit_many(&folder.previews).unwrap();
    assert_eq!(out.iter().map(|o| o.result.imported_count).sum::<usize>(), 3);
    assert_eq!(l.written(), 3);
}

// ── a file that fails part-way is still counted ────────────────────────────

#[test]
fn a_file_whose_statement_copy_fails_still_counts_the_rows_it_wrote() {
    let l = Ledger::new();
    let a = l.inbox("statement.csv", &statement());
    let mut store = l.store();
    let p = store.import_preview(&a).unwrap();
    // The default statements folder is `<data>/../statements`: make it a file.
    fs::write(l.tmp.path().join("statements"), b"not a directory").unwrap();

    let out = store.import_commit_many(&[p]).unwrap();
    assert!(out[0].error.is_some(), "the failed copy is reported");
    assert_eq!(l.written(), 3, "the journal was written before the copy failed");
    assert_eq!(out[0].result.imported_count, 3, "and every written row is counted");
}

#[test]
fn a_file_that_fails_before_writing_counts_nothing() {
    let l = Ledger::new();
    let a = l.inbox("statement.csv", &statement());
    let mut store = l.store();
    let mut p = store.import_preview(&a).unwrap();
    p.journal_paths.clear(); // a hand-built preview with no destination
    let out = store.import_commit_many(&[p]).unwrap();
    assert!(out[0].error.is_some());
    assert_eq!(out[0].result.imported_count, 0);
    assert_eq!(l.written(), 0);
}
