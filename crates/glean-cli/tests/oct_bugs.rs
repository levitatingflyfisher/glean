//! Regressions for the four bugs the Go differential port found in the
//! October 2026 surface (glean-go `docs/port-oct-2026-report.md`, "Rust bugs
//! found"). Each drives the built binary, because each bug lives in what a
//! real process prints, exits with, or leaves in the journal.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn glean() -> Command {
    Command::new(env!("CARGO_BIN_EXE_glean"))
}

fn manifest() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

/// A private copy of `tests/sample` (the Corner Grocery charge lives in `simple.journal`).
fn simple(tmp: &Path) -> PathBuf {
    let dir = tmp.join("simple");
    std::fs::create_dir_all(&dir).unwrap();
    for f in ["glean.toml", "accounts.journal", "simple.journal"] {
        std::fs::copy(manifest().join("tests/sample").join(f), dir.join(f)).unwrap();
    }
    dir
}

/// A private copy of glean-core's scope fixture (the Train is tagged on one leg).
fn scoped(tmp: &Path) -> PathBuf {
    let dir = tmp.join("scope");
    std::fs::create_dir_all(&dir).unwrap();
    for f in ["glean.toml", "accounts.journal", "2025.journal", "2026.journal"] {
        std::fs::copy(manifest().join("../glean-core/tests/scope_fixture").join(f), dir.join(f)).unwrap();
    }
    dir
}

fn run(dir: &Path, args: &[&str]) -> Output {
    glean().arg("--dir").arg(dir).args(args).output().unwrap()
}

fn out(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).into_owned()
}

fn err(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}

// ── 1. A year past chrono's range used to filter nothing ──────────────────

#[test]
fn an_out_of_range_year_is_a_usage_error_not_every_transaction() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = simple(tmp.path());
    for cmd in [
        vec!["export", "--year", "262143"],
        vec!["search", "Corner Grocery", "--year", "300000"],
        vec!["review", "--year", "300000"],
        vec!["status", "--year", "300000"],
        vec!["tag", "list", "--year", "1899"],
        vec!["tag", "totals", "trip:x", "--year", "10000"],
        vec!["tithing", "--year", "300000"],
        vec!["void", "--detect", "--year", "300000"],
        vec!["export", "--year", "300000", "--month", "3"],
    ] {
        let o = run(&dir, &cmd);
        assert_eq!(o.status.code(), Some(2), "{cmd:?} must be a usage error: {}{}", out(&o), err(&o));
        assert!(out(&o).is_empty(), "{cmd:?} printed a report: {}", out(&o));
        assert!(err(&o).contains("1900") && err(&o).contains("9999"), "{cmd:?} names the range: {}", err(&o));
    }
}

#[test]
fn categorize_with_an_out_of_range_year_rewrites_nothing() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = simple(tmp.path());
    let before = std::fs::read(dir.join("simple.journal")).unwrap();
    let o = run(&dir, &["categorize", "Corner Grocery", "expenses:test", "--year", "300000"]);
    assert_eq!(o.status.code(), Some(2), "{}{}", out(&o), err(&o));
    assert_eq!(std::fs::read(dir.join("simple.journal")).unwrap(), before, "the journal changed");
}

#[test]
fn out_of_range_dates_and_months_are_usage_errors_too() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = simple(tmp.path());
    for cmd in [
        vec!["export", "--from", "1899-12-31"],
        vec!["export", "--to", "+10000-01-01"],
        vec!["export", "--month", "1899-12"],
        vec!["export", "--month", "0000-01"],
    ] {
        let o = run(&dir, &cmd);
        assert_eq!(o.status.code(), Some(2), "{cmd:?}: {}{}", out(&o), err(&o));
        assert!(err(&o).contains("1900"), "{cmd:?} names the range: {}", err(&o));
    }
    // The edges of the range still work, and the old non-numeric text stands.
    assert!(run(&dir, &["export", "--year", "1900"]).status.success());
    assert!(run(&dir, &["export", "--year", "9999"]).status.success());
    assert!(run(&dir, &["export", "--from", "1900-01-01", "--to", "9999-12-31"]).status.success());
    assert!(run(&dir, &["export", "--month", "9999-12"]).status.success());
    let o = run(&dir, &["export", "--year", "abc"]);
    assert_eq!(o.status.code(), Some(2));
    assert!(err(&o).contains("invalid digit found in string"), "{}", err(&o));
}

// ── 2. `tag add` completing a leg-only tag said it changed nothing ─────────

const TRAIN: &str = "00000000-0000-4000-a000-000000000106";

#[test]
fn tag_add_reports_a_leg_completion_as_a_write() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = scoped(tmp.path());
    let before = std::fs::read_to_string(dir.join("2026.journal")).unwrap();
    let o = run(&dir, &["tag", "add", TRAIN, "--tag", "trip:alps"]);
    assert!(o.status.success(), "{}", err(&o));
    let after = std::fs::read_to_string(dir.join("2026.journal")).unwrap();
    assert_ne!(before, after, "precondition: the journal is rewritten to tag every leg");
    assert!(!err(&o).contains("left alone"), "the journal changed; the output says not: {}", err(&o));
    assert!(err(&o).contains("every posting"), "it says what was written: {}", err(&o));
    assert!(out(&o).contains("Tagged 1 transaction(s)"), "{}", out(&o));

    // Run again: now it is a real no-op, and says so.
    let o = run(&dir, &["tag", "add", TRAIN, "--tag", "trip:alps"]);
    assert!(err(&o).contains("already tagged, left alone"), "{}", err(&o));
    assert!(out(&o).contains("Tagged 0 transaction(s)"), "{}", out(&o));
}

#[test]
fn tag_rm_of_a_leg_only_tag_names_the_universal_undo_which_is_exact() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = scoped(tmp.path());
    let before = std::fs::read_to_string(dir.join("2026.journal")).unwrap();
    let o = run(&dir, &["tag", "rm", TRAIN, "--tag", "trip:alps"]);
    assert!(o.status.success(), "{}", err(&o));
    assert!(out(&o).contains("Untagged 1 transaction(s)"), "{}", out(&o));
    let e = err(&o);
    assert!(e.contains("Undo: glean undo"), "{e}");
    assert!(!e.contains("glean tag add"), "no inverse command that would tag every leg: {e}");
    // `tag add` would put the tag on every posting; `glean undo` puts it back
    // on just the leg it was on.
    assert!(run(&dir, &["undo"]).status.success());
    assert_eq!(std::fs::read_to_string(dir.join("2026.journal")).unwrap(), before);
}

// ── 3. An empty CSV is not "an unrecognized format" ───────────────────────

#[test]
fn an_empty_csv_says_it_is_empty() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = simple(tmp.path());
    for (name, bytes) in [("empty.csv", &b""[..]), ("blank.csv", b"\xef\xbb\xbf \r\n\t\n")] {
        let csv = tmp.path().join(name);
        std::fs::write(&csv, bytes).unwrap();
        let o = run(&dir, &["import", csv.to_str().unwrap(), "--yes"]);
        assert_eq!(o.status.code(), Some(1), "{}{}", out(&o), err(&o));
        assert_eq!(err(&o), format!("Error: {} is empty — nothing to import\n", csv.display()));
        assert!(!err(&o).contains("custom_parser"), "{}", err(&o));
    }
}

#[test]
fn a_header_only_unknown_csv_is_still_unrecognized() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = simple(tmp.path());
    let csv = tmp.path().join("mystery.csv");
    std::fs::write(&csv, "When,What,How Much\n").unwrap();
    let o = run(&dir, &["import", csv.to_str().unwrap(), "--yes"]);
    assert_eq!(o.status.code(), Some(1));
    assert!(err(&o).contains("[[import.custom_parser]]"), "{}", err(&o));
    assert!(!err(&o).contains("is empty"), "{}", err(&o));
}

// ── 4. `status --json` dropped the date half of its scope ─────────────────

#[test]
fn status_json_scope_carries_the_dates() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = scoped(tmp.path());
    let json = |args: &[&str]| -> serde_json::Value {
        let o = run(&dir, args);
        assert!(o.status.success(), "{}", err(&o));
        serde_json::from_str(&out(&o)).unwrap()
    };
    let v = json(&["status", "--account", "liabilities:credit:sample-card", "--from", "2025-12-01", "--to", "2026-01-31", "--json"]);
    assert_eq!(v["scope"]["from"], "2025-12-01");
    assert_eq!(v["scope"]["to"], "2026-01-31");
    let v = json(&["status", "--tag", "trip:alps", "--year", "2026", "--json"]);
    assert_eq!(v["scope"]["from"], "2026-01-01");
    assert_eq!(v["scope"]["to"], "2026-12-31");
    let v = json(&["status", "--tag", "trip:alps", "--month", "2025-12", "--json"]);
    assert_eq!(v["scope"]["from"], "2025-12-01");
    assert_eq!(v["scope"]["to"], "2025-12-31");
    let v = json(&["status", "--tag", "trip:alps", "--from", "2026-01-02", "--json"]);
    assert_eq!(v["scope"]["from"], "2026-01-02");
    assert_eq!(v["scope"]["to"], serde_json::Value::Null);
}
