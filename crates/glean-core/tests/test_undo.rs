//! Undo import — end-to-end tests.
//!
//! Every test runs against a temp copy of the standard fixture directory
//! plus a fresh chase_checking CSV, then exercises import + undo through
//! the GleanStore facade.

use glean_core::store::GleanStore;
use std::{fs, path::Path, path::PathBuf};
use tempfile::TempDir;

/// Copy the fixture journal/toml files into a fresh temp data_dir.
fn setup_import_dir() -> (TempDir, PathBuf) {
    let tmp = tempfile::tempdir().unwrap();
    let data_dir = tmp.path().join("data");
    fs::create_dir_all(&data_dir).unwrap();
    let fixture_dir = Path::new("tests/sample");
    for entry in walkdir::WalkDir::new(fixture_dir).min_depth(1).max_depth(1) {
        let entry = entry.unwrap();
        let name = entry.file_name().to_string_lossy();
        if name.ends_with(".journal") || name.ends_with(".toml") {
            fs::copy(entry.path(), data_dir.join(&*name)).unwrap();
        }
    }
    let csv_dest = tmp.path().join("chase_checking.csv");
    fs::copy("tests/sample/import/chase_checking.csv", &csv_dest).unwrap();
    (tmp, csv_dest)
}

// 1. ─────────────────────────────────────────────────────────────────────
#[test]
fn import_commit_generates_batch_id() {
    let (tmp, csv_path) = setup_import_dir();
    let data_dir = tmp.path().join("data");
    let mut store = GleanStore::from_dir(&data_dir).unwrap();

    let preview = store.import_preview(&csv_path).unwrap();
    let result = store.import_commit(&preview).unwrap();
    let bid = result.batch_id.expect("import_commit must return a batch_id");
    // Parse as UUID to confirm shape.
    assert!(uuid::Uuid::parse_str(&bid).is_ok(),
        "batch_id must be a valid UUID; got {bid:?}");
}

// 2. ─────────────────────────────────────────────────────────────────────
#[test]
fn import_commit_writes_sidecar_entry() {
    let (tmp, csv_path) = setup_import_dir();
    let data_dir = tmp.path().join("data").canonicalize().unwrap();
    let mut store = GleanStore::from_dir(&data_dir).unwrap();

    let preview = store.import_preview(&csv_path).unwrap();
    let result = store.import_commit(&preview).unwrap();
    let bid = result.batch_id.unwrap();

    let sidecar = data_dir.join(".glean").join("import_batches.jsonl");
    assert!(sidecar.exists(), "sidecar must be created after import_commit");
    let text = fs::read_to_string(&sidecar).unwrap();
    assert!(text.contains(&bid), "sidecar must contain the new batch_id");
    // Strict JSONL: each line parses as a JSON object
    for line in text.lines().filter(|l| !l.trim().is_empty()) {
        let v: serde_json::Value = serde_json::from_str(line).expect("valid JSONL entry");
        assert_eq!(v["institution"], "chase-checking");
        assert!(v["tx_count"].as_u64().unwrap() > 0);
    }
}

// 3. ─────────────────────────────────────────────────────────────────────
#[test]
fn import_commit_emits_batch_tag_on_every_transaction() {
    let (tmp, csv_path) = setup_import_dir();
    let data_dir = tmp.path().join("data");
    let mut store = GleanStore::from_dir(&data_dir).unwrap();

    let preview = store.import_preview(&csv_path).unwrap();
    let tx_count = preview.new_transactions.len();
    let result = store.import_commit(&preview).unwrap();
    let bid = result.batch_id.unwrap();

    let journal_text = fs::read_to_string(&result.journal_path).unwrap();
    let needle = format!("; glean-import-batch: {bid}");
    let occurrences = journal_text.matches(&needle).count();
    assert_eq!(occurrences, tx_count,
        "every imported transaction must carry the batch tag");
}

// 4. ─────────────────────────────────────────────────────────────────────
#[test]
fn undo_last_import_removes_all_transactions() {
    let (tmp, csv_path) = setup_import_dir();
    let data_dir = tmp.path().join("data").canonicalize().unwrap();
    let mut store = GleanStore::from_dir(&data_dir).unwrap();

    let preview = store.import_preview(&csv_path).unwrap();
    let tx_count = preview.new_transactions.len();
    assert!(tx_count > 0, "fixture requires non-duplicate transactions");
    let result = store.import_commit(&preview).unwrap();
    let bid = result.batch_id.clone().unwrap();
    let journal_path = result.journal_path.clone();

    let undo = store.undo_last_import().unwrap();
    assert_eq!(undo.tx_removed, tx_count);
    assert_eq!(undo.batch_id, bid);

    // Verify the journal no longer contains the batch tag.
    let journal_text = fs::read_to_string(&journal_path).unwrap();
    let needle = format!("; glean-import-batch: {bid}");
    assert!(
        !journal_text.contains(&needle),
        "journal must not contain the removed batch tag; got:\n{journal_text}"
    );
}

// 5. ─────────────────────────────────────────────────────────────────────
#[test]
fn undo_last_import_updates_sidecar() {
    let (tmp, csv_path) = setup_import_dir();
    let data_dir = tmp.path().join("data").canonicalize().unwrap();
    let mut store = GleanStore::from_dir(&data_dir).unwrap();

    let preview = store.import_preview(&csv_path).unwrap();
    let result = store.import_commit(&preview).unwrap();
    let bid = result.batch_id.unwrap();

    store.undo_last_import().unwrap();

    let sidecar = data_dir.join(".glean").join("import_batches.jsonl");
    // File may still exist but must not contain the undone batch
    if sidecar.exists() {
        let text = fs::read_to_string(&sidecar).unwrap();
        assert!(!text.contains(&bid),
            "sidecar must not contain the undone batch id");
    }

    // And list_recent_import_batches must no longer return it.
    let recent = store.list_recent_import_batches(10).unwrap();
    assert!(recent.iter().all(|b| b.batch_id != bid));
}

// 6. ─────────────────────────────────────────────────────────────────────
#[test]
fn undo_last_import_preserves_untouched_transactions_in_same_file() {
    let (tmp, csv_path) = setup_import_dir();
    let data_dir = tmp.path().join("data").canonicalize().unwrap();
    let mut store = GleanStore::from_dir(&data_dir).unwrap();

    // First import
    let preview1 = store.import_preview(&csv_path).unwrap();
    let r1 = store.import_commit(&preview1).unwrap();
    let bid1 = r1.batch_id.unwrap();
    let journal_path = r1.journal_path.clone();

    // Copy in a slightly different CSV so we get new (non-duplicate) tx into
    // the same journal-month file.
    let csv2 = tmp.path().join("chase_checking2.csv");
    fs::write(&csv2,
        "Details,Posting Date,Description,Amount,Type,Balance,Check or Slip #\n\
         DEBIT,03/20/2026,MYSTERY STORE,-10.00,DEBIT_CARD,4800.00,\n\
         DEBIT,03/21/2026,DIFFERENT PLACE,-20.00,DEBIT_CARD,4780.00,\n"
    ).unwrap();

    // Force store to re-read journals so duplicate detection accounts for
    // the already-imported batch.
    drop(store);
    let mut store = GleanStore::from_dir(&data_dir).unwrap();
    let preview2 = store.import_preview(&csv2).unwrap();
    assert!(preview2.new_transactions.len() >= 2);
    let r2 = store.import_commit(&preview2).unwrap();
    let bid2 = r2.batch_id.unwrap();
    assert_ne!(bid1, bid2);

    // Undo only the second batch
    let undo = store.undo_import_batch(&bid2).unwrap();
    assert_eq!(undo.tx_removed, 2);

    // Journal must still carry the first batch's tag but not the second.
    let text = fs::read_to_string(&journal_path).unwrap();
    assert!(text.contains(&format!("; glean-import-batch: {bid1}")),
        "first batch tx must still be present");
    assert!(!text.contains(&format!("; glean-import-batch: {bid2}")),
        "second batch tx must be removed");
}

// 7. ─────────────────────────────────────────────────────────────────────
#[test]
fn undo_import_batch_by_id() {
    let (tmp, csv_path) = setup_import_dir();
    let data_dir = tmp.path().join("data").canonicalize().unwrap();
    let mut store = GleanStore::from_dir(&data_dir).unwrap();

    let preview = store.import_preview(&csv_path).unwrap();
    let tx_count = preview.new_transactions.len();
    let result = store.import_commit(&preview).unwrap();
    let bid = result.batch_id.unwrap();

    let undo = store.undo_import_batch(&bid).unwrap();
    assert_eq!(undo.batch_id, bid);
    assert_eq!(undo.tx_removed, tx_count);
    assert!(!undo.journal_files_touched.is_empty());
}

// 8. ─────────────────────────────────────────────────────────────────────
#[test]
fn undo_import_batch_unknown_id_errors() {
    let (tmp, _csv_path) = setup_import_dir();
    let data_dir = tmp.path().join("data");
    let mut store = GleanStore::from_dir(&data_dir).unwrap();

    let err = store.undo_import_batch("00000000-0000-0000-0000-000000000000")
        .unwrap_err();
    let msg = err.to_string().to_lowercase();
    assert!(msg.contains("not found") || msg.contains("batch"),
        "error must mention batch not found; got: {msg}");
}

// 9. ─────────────────────────────────────────────────────────────────────
#[test]
fn undo_last_import_empty_sidecar_errors() {
    let (tmp, _csv_path) = setup_import_dir();
    let data_dir = tmp.path().join("data");
    let mut store = GleanStore::from_dir(&data_dir).unwrap();

    let err = store.undo_last_import().unwrap_err();
    let msg = err.to_string().to_lowercase();
    assert!(msg.contains("no imports") || msg.contains("not found"),
        "error must mention no imports to undo; got: {msg}");
}

// 10. ────────────────────────────────────────────────────────────────────
#[test]
fn undo_rebuilds_cache_correctly() {
    let (tmp, csv_path) = setup_import_dir();
    let data_dir = tmp.path().join("data").canonicalize().unwrap();

    // Measure baseline tx count in March 2026 before any import
    let baseline = {
        let s = GleanStore::from_dir(&data_dir).unwrap();
        s.export_transactions(Some(2026), Some(3)).unwrap().len()
    };

    let mut store = GleanStore::from_dir(&data_dir).unwrap();
    let preview = store.import_preview(&csv_path).unwrap();
    let tx_count = preview.new_transactions.len();
    assert!(tx_count > 0, "fixture must yield non-duplicate rows to import");
    store.import_commit(&preview).unwrap();

    // Reopen to pick up the newly imported tx in cache
    drop(store);
    let mid = {
        let s = GleanStore::from_dir(&data_dir).unwrap();
        s.export_transactions(Some(2026), Some(3)).unwrap().len()
    };
    assert_eq!(mid, baseline + tx_count,
        "after import, March cache should gain exactly tx_count rows");

    let mut store = GleanStore::from_dir(&data_dir).unwrap();
    store.undo_last_import().unwrap();

    // After undo, cache (rebuilt inside store) should equal baseline
    let after = store.export_transactions(Some(2026), Some(3)).unwrap().len();
    assert_eq!(after, baseline,
        "after undo, March cache should return to baseline");
}

// 11. ────────────────────────────────────────────────────────────────────
#[test]
fn undo_with_manually_edited_transaction_still_removes_it() {
    let (tmp, csv_path) = setup_import_dir();
    let data_dir = tmp.path().join("data").canonicalize().unwrap();
    let mut store = GleanStore::from_dir(&data_dir).unwrap();

    let preview = store.import_preview(&csv_path).unwrap();
    let result = store.import_commit(&preview).unwrap();
    let bid = result.batch_id.clone().unwrap();
    let journal_path = result.journal_path.clone();

    // Manually edit one transaction's payee in the journal — the
    // batch tag is still there, so undo must still remove it.
    let original = fs::read_to_string(&journal_path).unwrap();
    let edited = original.replace("CORNER GROCERY", "EDITED PAYEE");
    assert_ne!(original, edited, "sample must contain CORNER GROCERY");
    fs::write(&journal_path, &edited).unwrap();

    // Reload store so cache reflects the edit
    drop(store);
    let mut store = GleanStore::from_dir(&data_dir).unwrap();

    let undo = store.undo_import_batch(&bid).unwrap();
    assert!(undo.tx_removed > 0, "manually-edited tx must still be removable");

    let text = fs::read_to_string(&journal_path).unwrap();
    assert!(!text.contains("EDITED PAYEE"),
        "manually-edited tx should have been removed along with the batch");
}
