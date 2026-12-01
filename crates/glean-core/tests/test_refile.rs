//! `glean refile` (leftovers item 2): transactions an old import left in the
//! wrong month's journal move to their own, byte for byte, as one undoable
//! change.

use glean_core::store::GleanStore;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

const ACCOUNTS: &str = "\
account assets:checking
account expenses:food
account income:salary
";

/// January's file as an old import left it: its own rows, plus February's
/// and March's, a voided February block with its marker, a comment glued to
/// one moved row, and a preamble that stays.
const JANUARY: &str = "\
; Imported from the 2025 statement
; (this preamble stays in January)

2025-01-05 ! JANUARY GROCER
    ; glean-id: 10000000-0000-4000-8000-000000000001
    expenses:food  $10.00
    assets:checking

; the February rent, hand-noted
2025-02-03 ! FEBRUARY RENT
    ; glean-id: 10000000-0000-4000-8000-000000000002
    expenses:food  $20.00
    assets:checking

; glean-void: 2026-09-01 duplicate
; 2025-02-10 ! FEBRUARY DUPLICATE
;     ; glean-id: 10000000-0000-4000-8000-000000000003
;     expenses:food  $99.00  ; made-up amount
;     assets:checking

2025-01-20 * JANUARY PAY
    ; glean-id: 10000000-0000-4000-8000-000000000004
    assets:checking  $500.00
    income:salary

2025-03-09 ! MARCH GROCER
    ; glean-id: 10000000-0000-4000-8000-000000000005
    expenses:food  $30.00
    assets:checking

2025-02-03 ! FEBRUARY SECOND SAME DAY
    ; glean-id: 10000000-0000-4000-8000-000000000006
    expenses:food  $5.00
    assets:checking
";

/// February's file already holds one row, dated after the moved ones but one.
const FEBRUARY: &str = "\
2025-02-01 * FEBRUARY EXISTING EARLY
    ; glean-id: 10000000-0000-4000-8000-000000000007
    expenses:food  $1.00
    assets:checking

2025-02-05 * FEBRUARY EXISTING LATE
    ; glean-id: 10000000-0000-4000-8000-000000000008
    expenses:food  $2.00
    assets:checking
";

struct Ledger {
    tmp: tempfile::TempDir,
}

impl Ledger {
    fn new() -> Self {
        let tmp = tempfile::tempdir().unwrap();
        let d = tmp.path().join("data");
        fs::create_dir_all(d.join("2025")).unwrap();
        fs::write(d.join("accounts.journal"), ACCOUNTS).unwrap();
        fs::write(d.join("glean.toml"), "[tithing]\nbase_accounts = [\"income:salary\"]\nrate = 0.10\n").unwrap();
        fs::write(d.join("2025/01-january.journal"), JANUARY).unwrap();
        fs::write(d.join("2025/02-february.journal"), FEBRUARY).unwrap();
        Self { tmp }
    }
    fn data(&self) -> PathBuf {
        self.tmp.path().join("data")
    }
    fn read(&self, rel: &str) -> String {
        fs::read_to_string(self.data().join(rel)).unwrap()
    }
    fn snapshot(&self) -> BTreeMap<String, Vec<u8>> {
        let mut out = BTreeMap::new();
        for e in walkdir::WalkDir::new(self.data()).into_iter().flatten() {
            let rel = e.path().strip_prefix(self.data()).unwrap().to_string_lossy().to_string();
            if e.file_type().is_file() && !rel.starts_with(".glean") {
                out.insert(rel, fs::read(e.path()).unwrap());
            }
        }
        out
    }
}

fn ids_and_totals(store: &GleanStore) -> (Vec<String>, BTreeMap<String, String>) {
    let txs = store.export_transactions(None, None).unwrap();
    let mut ids: Vec<String> = txs.iter().map(|t| t.id.to_string()).collect();
    ids.sort();
    let mut totals: BTreeMap<String, rust_decimal::Decimal> = BTreeMap::new();
    for t in &txs {
        for p in &t.postings {
            *totals.entry(p.account.clone()).or_default() += p.amount;
        }
    }
    (ids, totals.into_iter().map(|(k, v)| (k, v.to_string())).collect())
}

#[test]
fn the_dry_run_counts_per_source_and_target_and_changes_nothing() {
    let l = Ledger::new();
    let before = l.snapshot();
    let store = GleanStore::from_dir(&l.data()).unwrap();
    let plan = store.refile_plan().unwrap();
    assert_eq!(plan.total, 4);
    assert_eq!(plan.moves.len(), 2);
    let feb = &plan.moves[0];
    assert_eq!((feb.from.as_str(), feb.to.as_str()), ("2025/01-january.journal", "2025/02-february.journal"));
    assert_eq!((feb.transactions, feb.voided), (3, 1));
    let mar = &plan.moves[1];
    assert_eq!((mar.from.as_str(), mar.to.as_str()), ("2025/01-january.journal", "2025/03-march.journal"));
    assert_eq!((mar.transactions, mar.voided), (1, 0));
    assert_eq!(l.snapshot(), before, "a dry run writes nothing");
}

#[test]
fn refile_moves_every_block_to_its_month_byte_for_byte() {
    let l = Ledger::new();
    let mut store = GleanStore::from_dir(&l.data()).unwrap();
    let (ids, totals) = ids_and_totals(&store);
    let voided_before = store.list_voided().unwrap().len();

    let done = store.refile().unwrap();
    assert_eq!(done.total, 4);
    assert_eq!(done.files_changed, 3);

    assert_eq!(l.read("2025/01-january.journal"), "\
; Imported from the 2025 statement
; (this preamble stays in January)

2025-01-05 ! JANUARY GROCER
    ; glean-id: 10000000-0000-4000-8000-000000000001
    expenses:food  $10.00
    assets:checking

2025-01-20 * JANUARY PAY
    ; glean-id: 10000000-0000-4000-8000-000000000004
    assets:checking  $500.00
    income:salary
");
    assert_eq!(l.read("2025/02-february.journal"), "\
2025-02-01 * FEBRUARY EXISTING EARLY
    ; glean-id: 10000000-0000-4000-8000-000000000007
    expenses:food  $1.00
    assets:checking

; the February rent, hand-noted
2025-02-03 ! FEBRUARY RENT
    ; glean-id: 10000000-0000-4000-8000-000000000002
    expenses:food  $20.00
    assets:checking

2025-02-03 ! FEBRUARY SECOND SAME DAY
    ; glean-id: 10000000-0000-4000-8000-000000000006
    expenses:food  $5.00
    assets:checking

2025-02-05 * FEBRUARY EXISTING LATE
    ; glean-id: 10000000-0000-4000-8000-000000000008
    expenses:food  $2.00
    assets:checking

; glean-void: 2026-09-01 duplicate
; 2025-02-10 ! FEBRUARY DUPLICATE
;     ; glean-id: 10000000-0000-4000-8000-000000000003
;     expenses:food  $99.00  ; made-up amount
;     assets:checking
");
    assert_eq!(l.read("2025/03-march.journal"), "\
2025-03-09 ! MARCH GROCER
    ; glean-id: 10000000-0000-4000-8000-000000000005
    expenses:food  $30.00
    assets:checking
");

    // Same ids, same totals, same voided blocks — the voided one now unvoids
    // from February's file.
    let fresh = GleanStore::from_dir(&l.data()).unwrap();
    assert_eq!(ids_and_totals(&fresh), (ids, totals));
    assert_eq!(fresh.list_voided().unwrap().len(), voided_before);
}

#[test]
fn a_second_refile_moves_nothing() {
    let l = Ledger::new();
    let mut store = GleanStore::from_dir(&l.data()).unwrap();
    store.refile().unwrap();
    let after = l.snapshot();
    let entries = store.undo_history(usize::MAX).unwrap().len();
    let again = store.refile().unwrap();
    assert_eq!(again.total, 0);
    assert!(again.moves.is_empty());
    assert_eq!(l.snapshot(), after);
    assert_eq!(store.undo_history(usize::MAX).unwrap().len(), entries, "a no-op records nothing");
}

#[test]
fn undo_restores_the_original_bytes_and_redo_the_refiled_ones() {
    for no_load in [false, true] {
        let l = Ledger::new();
        let before = l.snapshot();
        let mut store = GleanStore::from_dir(&l.data()).unwrap();
        store.refile().unwrap();
        let after = l.snapshot();
        let head = store.undo_status().unwrap().undo.unwrap();
        assert!(head.description.starts_with("Refiled 4 transactions"), "{}", head.description);
        if no_load {
            GleanStore::undo_in(&l.data(), None).unwrap();
        } else {
            store.undo(None).unwrap();
        }
        assert_eq!(l.snapshot(), before, "no_load={no_load}: undo puts every file back");
        if no_load {
            GleanStore::redo_in(&l.data(), None).unwrap();
        } else {
            store.redo(None).unwrap();
        }
        assert_eq!(l.snapshot(), after, "no_load={no_load}: redo");
    }
}

#[test]
fn only_month_journals_take_part() {
    let l = Ledger::new();
    // A root journal holding a March row, and accounts.journal: neither is a
    // month journal, so neither is read or written.
    let root = "2025-03-01 * ROOT ROW\n    ; glean-id: 00000000-0000-4000-a000-0000000000aa\n    expenses:food  $3.00\n    assets:checking\n";
    fs::write(l.data().join("household.journal"), root).unwrap();
    let mut store = GleanStore::from_dir(&l.data()).unwrap();
    store.refile().unwrap();
    assert_eq!(fs::read_to_string(l.data().join("household.journal")).unwrap(), root);
    assert_eq!(fs::read_to_string(l.data().join("accounts.journal")).unwrap(), ACCOUNTS);
    assert!(!l.read("2025/03-march.journal").contains("ROOT ROW"));
}

#[test]
fn a_misfiled_row_without_a_glean_id_stays_and_is_counted() {
    let l = Ledger::new();
    let jan = format!("{JANUARY}\n2025-04-01 * HAND WRITTEN APRIL\n    expenses:food  $4.00\n    assets:checking\n");
    fs::write(l.data().join("2025/01-january.journal"), &jan).unwrap();
    let mut store = GleanStore::from_dir(&l.data()).unwrap();
    let done = store.refile().unwrap();
    assert_eq!(done.left_without_id, 1);
    assert!(l.read("2025/01-january.journal").contains("HAND WRITTEN APRIL"));
    assert!(!Path::new(&l.data().join("2025/04-april.journal")).exists());
}

/// A batch imported before per-month writes lists only January in the
/// import sidecar. After refile spreads its rows over three months,
/// `undo --batch` must still find every one of them — not strip January's,
/// drop the history entry, and strand the rest.
#[test]
fn undo_batch_finds_a_refiled_batchs_rows_in_every_month() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path().join("data");
    fs::create_dir_all(d.join("2025")).unwrap();
    fs::create_dir_all(d.join(".glean")).unwrap();
    fs::write(d.join("accounts.journal"), ACCOUNTS).unwrap();
    fs::write(d.join("glean.toml"), "[tithing]\nbase_accounts = [\"income:salary\"]\nrate = 0.10\n").unwrap();
    let batch = "11111111-2222-4333-8444-555555555555";
    let row = |date: &str, payee: &str, n: u32| format!(
        "{date} ! {payee}\n    ; glean-id: 00000000-0000-4000-a000-0000000001{n:02}\n    ; glean-import-batch: {batch}\n    expenses:food  $1.00\n    assets:checking\n"
    );
    let jan = [row("2025-01-03", "JAN ROW", 1), row("2025-02-04", "FEB ROW", 2), row("2025-03-05", "MAR ROW", 3)].join("\n");
    fs::write(d.join("2025/01-january.journal"), &jan).unwrap();
    fs::write(
        d.join(".glean/import_batches.jsonl"),
        format!("{{\"batch_id\":\"{batch}\",\"committed_at\":\"2026-01-01T00:00:00Z\",\"institution\":\"chase-checking\",\"tx_count\":3,\"source_file\":\"x.csv\",\"journal_files\":[\"2025/01-january.journal\"]}}\n"),
    ).unwrap();

    let mut store = GleanStore::from_dir(&d).unwrap();
    assert_eq!(store.refile().unwrap().total, 2);
    let undone = store.undo_import_batch(batch).unwrap();
    assert_eq!(undone.tx_removed, 3, "every row of the batch, wherever refile put it");
    for rel in ["2025/01-january.journal", "2025/02-february.journal", "2025/03-march.journal"] {
        let text = fs::read_to_string(d.join(rel)).unwrap();
        assert!(!text.contains("ROW"), "{rel}: {text}");
    }
}
