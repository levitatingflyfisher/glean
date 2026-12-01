//! First run (persona run 2026-10, R1/M-5): a new folder can become a journal.

use glean_core::store::{DirState, GleanStore, InitOptions};

#[test]
fn init_then_open_works_with_tithing_off() {
    let t = tempfile::tempdir().unwrap();
    let dir = t.path().join("books");
    let report = GleanStore::init_dir(&dir, &InitOptions { year: Some(2026), ..Default::default() }).unwrap();
    assert!(dir.join("glean.toml").is_file());
    assert!(dir.join("accounts.journal").is_file());
    assert!(dir.join("2026").is_dir());
    assert_eq!(report.created.len(), 5, "the folder, two files, the year and .gitignore: {report:?}");
    assert!(dir.join(".gitignore").is_file());
    assert_eq!(GleanStore::probe_dir(&dir), DirState::Ready);

    let store = GleanStore::from_dir(&dir).unwrap();
    let t = store.tithing_status(2026).unwrap();
    assert!(t.off, "tithing is off unless asked for");
    let n = store.five_numbers(2026, 3).unwrap();
    assert!(n.total_income.is_zero());
    assert!(store.list_accounts().unwrap().iter().any(|a| a == "expenses:giving:tithing"));
}

#[test]
fn init_with_a_rate_turns_tithing_on() {
    let t = tempfile::tempdir().unwrap();
    GleanStore::init_dir(t.path(), &InitOptions { tithing_rate: Some(rust_decimal_macros::dec!(0.10)), year: Some(2026) }).unwrap();
    let store = GleanStore::from_dir(t.path()).unwrap();
    let s = store.tithing_status(2026).unwrap();
    assert!(!s.off);
    assert_eq!(s.rate.to_string(), "0.1");
}

#[test]
fn init_refuses_to_overwrite_and_writes_nothing() {
    let t = tempfile::tempdir().unwrap();
    std::fs::write(t.path().join("glean.toml"), "# mine\n").unwrap();
    let err = GleanStore::init_dir(t.path(), &InitOptions::default()).unwrap_err().to_string();
    assert!(err.contains("glean.toml already exists") && err.contains("Nothing was changed"), "{err}");
    assert_eq!(std::fs::read_to_string(t.path().join("glean.toml")).unwrap(), "# mine\n");
    assert!(!t.path().join("accounts.journal").exists());

}

/// A folder with accounts and journals but no settings: set up by adding
/// glean.toml beside them; the existing accounts.journal is kept byte-for-byte
/// (no dead end: refusing here left "open it as it is", which also failed).
#[test]
fn init_beside_existing_journals_keeps_accounts_journal_untouched() {
    let t = tempfile::tempdir().unwrap();
    let mine = "account assets:checking:mine\n";
    std::fs::write(t.path().join("accounts.journal"), mine).unwrap();
    std::fs::create_dir(t.path().join("2026")).unwrap();
    std::fs::write(t.path().join("2026/03-march.journal"), "\
2026-03-01 * Pay
    assets:checking:mine   $10.00
    income:salary         -$10.00
").unwrap();
    assert_eq!(GleanStore::probe_dir(t.path()), DirState::JournalsWithoutConfig { journals: 2 });
    let r = GleanStore::init_dir(t.path(), &InitOptions { year: Some(2026), ..Default::default() }).unwrap();
    assert_eq!(std::fs::read_to_string(t.path().join("accounts.journal")).unwrap(), mine);
    assert_eq!(r.kept.len(), 1, "{r:?}");
    let store = GleanStore::from_dir(t.path()).expect("the folder opens now");
    assert_eq!(store.five_numbers(2026, 3).unwrap().total_income.to_string(), "10.00");
}

#[test]
fn init_rejects_a_bad_rate() {
    let t = tempfile::tempdir().unwrap();
    let err = GleanStore::init_dir(t.path(), &InitOptions { tithing_rate: Some(rust_decimal_macros::dec!(10.0)), year: None }).unwrap_err();
    assert!(err.to_string().contains("from 0 (off) to 1"), "{err}");
    assert!(!t.path().join("glean.toml").exists());
}

#[test]
fn opening_a_folder_that_is_not_a_journal_says_how_to_start_one() {
    let t = tempfile::tempdir().unwrap();
    let err = GleanStore::from_dir(t.path()).err().unwrap().to_string();
    assert!(err.contains("not a glean journal yet") && err.contains("glean init"), "{err}");
    let err = GleanStore::from_dir(&t.path().join("missing")).err().unwrap().to_string();
    assert!(err.contains("No such folder") && err.contains("missing"), "{err}");
}
