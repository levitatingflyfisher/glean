use glean_core::error::GleanError;
use glean_core::store::GleanStore;
use rust_decimal_macros::dec;
use std::fs;
use tempfile::tempdir;
use uuid::Uuid;

fn minimal_toml() -> &'static str {
    "[tithing]\nbase_accounts = [\"income:salary\"]\nexclude_accounts = []\nrate = 0.10\n\n[sync]\njournal_dir = \".\"\ncache_path = \":memory:\"\n"
}
fn id(n: u8) -> Uuid { format!("10000000-0000-4000-8000-0000000000{n:02}").parse().unwrap() }

/// Two pending card charges and one reviewed salary, March 2026.
const JOURNAL: &str = "\
2026-03-05 ! Corner Grocery
    ; glean-id: 10000000-0000-4000-8000-000000000001
    expenses:food                                $100.00
    liabilities:credit:amex                      -$100.00

2026-03-06 ! Target
    ; glean-id: 10000000-0000-4000-8000-000000000002
    expenses:shopping                            $40.00
    liabilities:credit:amex                      -$40.00

2026-03-10 * Acme Payroll
    ; glean-id: 10000000-0000-4000-8000-000000000003
    assets:checking:chase                        $5000.00
    income:salary                                -$5000.00
";

fn store_with(journal: &str) -> (tempfile::TempDir, GleanStore) {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), minimal_toml()).unwrap();
    fs::create_dir_all(dir.path().join("2026")).unwrap();
    fs::write(dir.path().join("2026/03-march.journal"), journal).unwrap();
    let store = GleanStore::from_dir(dir.path()).unwrap();
    (dir, store)
}

#[test]
fn void_removes_the_transaction_from_the_cache_and_the_numbers() {
    let (_dir, mut store) = store_with(JOURNAL);
    let before = store.five_numbers(2026, 3).unwrap();
    store.void_transaction(id(1), "duplicate", false).unwrap();
    let after = store.five_numbers(2026, 3).unwrap();
    assert_eq!(before.total_expenses - after.total_expenses, dec!(100.00));
    assert!(store.export_transactions(Some(2026), Some(3)).unwrap().iter().all(|t| t.id != id(1)));
}

#[test]
fn void_refuses_a_reviewed_transaction_unless_forced() {
    let (_dir, mut store) = store_with(JOURNAL);
    let err = store.void_transaction(id(3), "duplicate", false).unwrap_err();
    assert!(matches!(err, GleanError::ValidationError(ref m) if m.contains("reviewed") && m.contains("--force")), "got {err:?}");
    store.void_transaction(id(3), "duplicate", true).unwrap();
    assert!(store.export_transactions(Some(2026), None).unwrap().iter().all(|t| t.id != id(3)));
}

#[test]
fn unvoid_brings_it_back_and_the_file_matches_the_original() {
    let (dir, mut store) = store_with(JOURNAL);
    store.void_transaction(id(2), "duplicate", false).unwrap();
    store.unvoid_transaction(id(2)).unwrap();
    assert_eq!(fs::read_to_string(dir.path().join("2026/03-march.journal")).unwrap(), JOURNAL);
    assert!(store.export_transactions(Some(2026), None).unwrap().iter().any(|t| t.id == id(2)));
}

#[test]
fn list_voided_reports_marker_reason_and_legacy_flag() {
    let (dir, mut store) = store_with(JOURNAL);
    store.void_transaction(id(1), "duplicate of abc", false).unwrap();
    // A legacy hand-voided block, appended by hand (this is the one place a
    // test writes a journal directly: it is simulating the user's editor).
    let path = dir.path().join("2026/03-march.journal");
    let mut text = fs::read_to_string(&path).unwrap();
    text.push_str("\n; 2026-03-07 ! Legacy\n;     ; glean-id: 10000000-0000-4000-8000-000000000009\n;     expenses:food   $1.00\n;     liabilities:credit:amex   -$1.00\n");
    fs::write(&path, text).unwrap();
    let store = GleanStore::from_dir(dir.path()).unwrap();

    let voided = store.list_voided().unwrap();
    assert_eq!(voided.len(), 2);
    let marked = voided.iter().find(|v| v.id == id(1)).unwrap();
    assert_eq!(marked.reason.as_deref(), Some("duplicate of abc"));
    assert_eq!(marked.payee, "Corner Grocery");
    assert_eq!(marked.amount, Some(dec!(100.00)));
    assert!(!marked.legacy);
    let legacy = voided.iter().find(|v| v.id == id(9)).unwrap();
    assert!(legacy.legacy);
    assert!(legacy.reason.is_none());
    let _ = store; // keep borrow simple
}

#[test]
fn migrate_dry_run_writes_nothing_and_real_run_marks_legacy_blocks() {
    let (dir, _store) = store_with(JOURNAL);
    let path = dir.path().join("2026/03-march.journal");
    fs::write(&path, format!("{JOURNAL}\n; 2026-03-07 ! Legacy\n;     ; glean-id: 10000000-0000-4000-8000-000000000009\n;     expenses:food   $1.00\n;     liabilities:credit:amex   -$1.00\n")).unwrap();
    let mut store = GleanStore::from_dir(dir.path()).unwrap();
    let before = fs::read_to_string(&path).unwrap();

    let dry = store.migrate_void_markers(true).unwrap();
    assert_eq!((dry.legacy_found, dry.marked), (1, 0));
    assert_eq!(fs::read_to_string(&path).unwrap(), before);

    let real = store.migrate_void_markers(false).unwrap();
    assert_eq!((real.legacy_found, real.marked), (1, 1));
    let after = fs::read_to_string(&path).unwrap();
    assert!(after.contains("; glean-void: ") && after.contains("duplicate (migrated)\n; 2026-03-07 ! Legacy"));
    assert!(store.list_voided().unwrap().iter().all(|v| !v.legacy));
}

#[test]
fn void_many_across_two_files_is_one_summary_and_skips_reviewed() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), minimal_toml()).unwrap();
    fs::create_dir_all(dir.path().join("2026")).unwrap();
    fs::write(dir.path().join("2026/03-march.journal"), JOURNAL).unwrap();
    fs::write(dir.path().join("2026/04-april.journal"), "2026-04-01 ! April Thing\n    ; glean-id: 10000000-0000-4000-8000-000000000004\n    expenses:food   $7.00\n    liabilities:credit:amex   -$7.00\n").unwrap();
    let mut store = GleanStore::from_dir(dir.path()).unwrap();
    let s = store.void_many(&[id(1), id(3), id(4)], "duplicate", false).unwrap();
    assert_eq!(s.voided, 2);
    assert_eq!(s.skipped_reviewed, vec![id(3)]);
    let left: Vec<Uuid> = store.export_transactions(Some(2026), None).unwrap().iter().map(|t| t.id).collect();
    assert_eq!(left, vec![id(2), id(3)]);
}

// ── unvoid_many: check every id, then write all-or-nothing ─────────────────
//
// `glean unvoid A B` used to restore A in its own rewrite and then fail on B,
// so the command reported failure after the journal had already changed.

fn journals_of(dir: &std::path::Path) -> Vec<(String, String)> {
    let mut v: Vec<(String, String)> = ["2026/03-march.journal", "2026/04-april.journal"]
        .iter()
        .filter_map(|p| fs::read_to_string(dir.join(p)).ok().map(|t| (p.to_string(), t)))
        .collect();
    v.sort();
    v
}

#[test]
fn unvoid_many_with_an_unknown_id_last_writes_nothing_and_names_it() {
    let (dir, mut store) = store_with(JOURNAL);
    store.void_many(&[id(1), id(2)], "duplicate", false).unwrap();
    let before = journals_of(dir.path());
    let err = store.unvoid_many(&[id(1), id(42)]).unwrap_err();
    assert!(matches!(err, GleanError::NotFound(ref m) if m.contains(&id(42).to_string())), "got {err:?}");
    assert_eq!(journals_of(dir.path()), before, "the valid id before it must not have been restored");
    assert!(store.export_transactions(Some(2026), None).unwrap().iter().all(|t| t.id != id(1)));
}

#[test]
fn unvoid_many_with_a_live_id_says_not_voided_and_writes_nothing() {
    let (dir, mut store) = store_with(JOURNAL);
    store.void_transaction(id(1), "duplicate", false).unwrap();
    let before = journals_of(dir.path());
    let err = store.unvoid_many(&[id(1), id(3)]).unwrap_err();
    assert!(
        matches!(err, GleanError::ValidationError(ref m) if m.contains(&id(3).to_string()) && m.contains("not voided")),
        "got {err:?}"
    );
    assert_eq!(journals_of(dir.path()), before);
}

#[test]
fn unvoid_many_restores_every_id_across_files_and_in_one_file() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), minimal_toml()).unwrap();
    fs::create_dir_all(dir.path().join("2026")).unwrap();
    fs::write(dir.path().join("2026/03-march.journal"), JOURNAL).unwrap();
    let april = "2026-04-01 ! April Thing\n    ; glean-id: 10000000-0000-4000-8000-000000000004\n    expenses:food   $7.00\n    liabilities:credit:amex   -$7.00\n";
    fs::write(dir.path().join("2026/04-april.journal"), april).unwrap();
    let mut store = GleanStore::from_dir(dir.path()).unwrap();
    store.void_many(&[id(1), id(2), id(4)], "duplicate", false).unwrap();

    // id(1) and id(2) share a file — their transforms must compose, not clobber.
    let n = store.unvoid_many(&[id(1), id(2), id(4)]).unwrap();
    assert_eq!(n, 3);
    assert_eq!(fs::read_to_string(dir.path().join("2026/03-march.journal")).unwrap(), JOURNAL);
    assert_eq!(fs::read_to_string(dir.path().join("2026/04-april.journal")).unwrap(), april);
    assert_eq!(store.export_transactions(Some(2026), None).unwrap().len(), 4);
}

#[test]
fn unvoid_many_ignores_a_repeated_id() {
    let (dir, mut store) = store_with(JOURNAL);
    store.void_transaction(id(2), "duplicate", false).unwrap();
    assert_eq!(store.unvoid_many(&[id(2), id(2)]).unwrap(), 1);
    assert_eq!(fs::read_to_string(dir.path().join("2026/03-march.journal")).unwrap(), JOURNAL);
}

/// A block voided by an older glean can hold a one-space posting (the
/// long-account writer bug, `a498788`), which the parser now refuses. Unvoiding
/// it must not write a journal the next load rejects — that would be exit 1
/// after the journal changed, the very shape `unvoid_many` exists to prevent.
#[test]
fn unvoid_refuses_to_restore_a_block_that_would_not_parse() {
    let voided_old = format!(
        "{JOURNAL}\n; glean-void: 2026-03-20 duplicate\n; 2026-03-07 ! Old Writer\n;     ; glean-id: 10000000-0000-4000-8000-000000000009\n;     expenses:food   $1.00\n;     liabilities:credit:amex:a-very-long-account-name-for-this-card -$1.00\n"
    );
    let (dir, mut store) = store_with(&voided_old);
    let bad_line = voided_old.lines().position(|l| l.contains("a-very-long")).unwrap() as u32 + 1;
    match store.unvoid_many(&[id(9)]).unwrap_err() {
        GleanError::ParseError { line, message, .. } => {
            assert_eq!(line, bad_line, "the line as it stands on disk");
            assert!(message.contains("two or more spaces"), "{message}");
            assert!(message.contains(&id(9).to_string()) && message.contains("commented-out"), "{message}");
        }
        other => panic!("expected ParseError, got {other:?}"),
    }
    assert_eq!(fs::read_to_string(dir.path().join("2026/03-march.journal")).unwrap(), voided_old);
}
