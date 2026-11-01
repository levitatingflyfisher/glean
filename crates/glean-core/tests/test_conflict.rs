use glean_core::conflict::{find_conflict_files, original_of_conflict};
use glean_core::store::GleanStore;
use std::fs;
use std::path::Path;
use tempfile::tempdir;

fn minimal_toml() -> &'static str {
    r#"
[tithing]
base_accounts = ["income:salary"]
exclude_accounts = []
rate = 0.10

[sync]
journal_dir = "."
cache_path = ":memory:"
"#
}

#[test]
fn find_conflict_files_detects_top_level_conflict() {
    let dir = tempdir().unwrap();
    fs::write(
        dir.path().join("accounts.sync-conflict-20260324-123456-ABCDE.journal"),
        "",
    )
    .unwrap();
    fs::write(dir.path().join("accounts.journal"), "").unwrap();

    let conflicts = find_conflict_files(dir.path());
    assert_eq!(conflicts.len(), 1);
    assert!(conflicts[0]
        .file_name()
        .unwrap()
        .to_str()
        .unwrap()
        .contains(".sync-conflict-"));
}

#[test]
fn find_conflict_files_detects_conflict_in_year_subdir() {
    let dir = tempdir().unwrap();
    let subdir = dir.path().join("2026");
    fs::create_dir_all(&subdir).unwrap();
    fs::write(
        subdir.join("03-march.sync-conflict-20260324-120000-DEVID.journal"),
        "",
    )
    .unwrap();
    fs::write(subdir.join("03-march.journal"), "").unwrap();

    let conflicts = find_conflict_files(dir.path());
    assert_eq!(conflicts.len(), 1, "conflict in year subdir must be detected");
}

#[test]
fn find_conflict_files_returns_empty_for_clean_dir() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("accounts.journal"), "").unwrap();

    let conflicts = find_conflict_files(dir.path());
    assert!(conflicts.is_empty());
}

#[test]
fn original_of_conflict_parses_correctly() {
    let conflict = Path::new("/home/user/.glean/data/2026/03-march.sync-conflict-20260324-123456-ABCDE.journal");
    let original = original_of_conflict(conflict).unwrap();
    assert_eq!(original.file_name().unwrap().to_str().unwrap(), "03-march.journal");
}

#[test]
fn store_conflict_files_returns_detected_conflicts() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), minimal_toml()).unwrap();
    fs::write(
        dir.path().join("accounts.sync-conflict-20260324-123456-ABCDE.journal"),
        "",
    )
    .unwrap();

    let store = GleanStore::from_dir(dir.path()).unwrap();
    assert_eq!(
        store.conflict_files().len(),
        1,
        "GleanStore must expose conflict files detected at startup"
    );
}

#[test]
fn import_refuses_conflict_file() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), minimal_toml()).unwrap();

    let store = GleanStore::from_dir(dir.path()).unwrap();
    // A Syncthing conflict filename — create a dummy file so the path can be opened
    let conflict_csv = dir.path().join("20260301-chase.sync-conflict-20260324-120000-ABCDE.csv");
    fs::write(&conflict_csv, "").unwrap();

    let result = store.import_preview(&conflict_csv);
    assert!(
        result.is_err(),
        "import_preview must refuse a Syncthing conflict file"
    );
    let err_msg = match result {
        Ok(_) => panic!("expected error"),
        Err(e) => e.to_string(),
    };
    assert!(
        err_msg.contains("conflict") || err_msg.contains("sync-conflict"),
        "error must mention conflict: {err_msg}"
    );
}

// ── resolve_conflict only touches conflicts glean found in its own folder ────
//
// The desktop app passes the path back from the page. A script in the page
// must not be able to name some other file for glean to delete or copy over.

fn store_with_one_conflict() -> (tempfile::TempDir, std::path::PathBuf) {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), minimal_toml()).unwrap();
    fs::write(dir.path().join("accounts.journal"), "; original\n").unwrap();
    let conflict = dir.path().join("accounts.sync-conflict-20260324-123456-ABCDE.journal");
    fs::write(&conflict, "; conflict\n").unwrap();
    (dir, conflict)
}

#[test]
fn resolve_conflict_refuses_a_path_outside_the_store() {
    let (dir, _) = store_with_one_conflict();
    let elsewhere = tempdir().unwrap();
    let victim = elsewhere.path().join("notes.sync-conflict-20260324-123456-ABCDE.txt");
    fs::write(&victim, "keep me").unwrap();
    fs::write(elsewhere.path().join("notes.txt"), "original").unwrap();

    let mut store = GleanStore::from_dir(dir.path()).unwrap();
    assert!(store.resolve_conflict(&victim, false).is_err(), "a file outside the store must be refused");
    assert!(store.resolve_conflict(&victim, true).is_err(), "a file outside the store must be refused");
    assert!(victim.exists(), "the refused file must not be deleted");
    assert_eq!(fs::read_to_string(elsewhere.path().join("notes.txt")).unwrap(), "original");
}

#[test]
fn resolve_conflict_refuses_a_file_in_the_store_that_is_not_a_found_conflict() {
    let (dir, _) = store_with_one_conflict();
    let mut store = GleanStore::from_dir(dir.path()).unwrap();
    let journal = dir.path().join("accounts.journal");
    assert!(store.resolve_conflict(&journal, false).is_err());
    assert!(journal.exists(), "a journal that is not a conflict file must not be deleted");
}

#[test]
fn resolve_conflict_still_resolves_a_found_conflict() {
    let (dir, conflict) = store_with_one_conflict();
    let mut store = GleanStore::from_dir(dir.path()).unwrap();
    store.resolve_conflict(&conflict, true).unwrap();
    assert!(!conflict.exists());
    assert_eq!(fs::read_to_string(dir.path().join("accounts.journal")).unwrap(), "; conflict\n");
    assert!(store.conflict_files().is_empty());
}
