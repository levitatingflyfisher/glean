//! Integration tests for `glean note set --from-file <PATH|-> [--dry-run]`.
//!
//! Driven against the compiled `glean` binary on synthetic, made-up books in a
//! temporary directory. Never touches any real ledger.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

fn glean() -> Command {
    Command::new(env!("CARGO_BIN_EXE_glean"))
}

const TOML: &str = "[tithing]
base_accounts = [\"income:salary\"]
exclude_accounts = []
rate = 0.10

[sync]
journal_dir = \".\"
cache_path = \":memory:\"
";

const ID1: &str = "10000000-0000-4000-8000-000000000001";
const ID2: &str = "10000000-0000-4000-8000-000000000002";
const ID3: &str = "10000000-0000-4000-8000-000000000003";
const UNKNOWN_ID: &str = "10000000-0000-4000-8000-0000000000ff";

const FEB_JOURNAL: &str = "2026-02-14 * Sample Bakery
    ; glean-id: 10000000-0000-4000-8000-000000000001
    ; glean-notes: Old memo, keep?
    expenses:food:groceries               $25.00
    assets:checking:sample-bank          -$25.00
";

const MAR_JOURNAL: &str = "2026-03-05 ! Corner Market
    ; glean-id: 10000000-0000-4000-8000-000000000002
    expenses:uncategorized                $50.00
    assets:checking:sample-bank          -$50.00

2026-03-18 ! Valley Hardware
    ; glean-id: 10000000-0000-4000-8000-000000000003
    expenses:uncategorized                $75.00
    liabilities:credit:sample-card       -$75.00
";

fn make_books(tmp: &Path) -> PathBuf {
    let dir = tmp.join("books");
    std::fs::create_dir_all(dir.join("2026")).unwrap();
    std::fs::write(dir.join("glean.toml"), TOML).unwrap();
    std::fs::write(dir.join("2026/02-february.journal"), FEB_JOURNAL).unwrap();
    std::fs::write(dir.join("2026/03-march.journal"), MAR_JOURNAL).unwrap();
    dir
}

fn run(dir: &Path, args: &[&str]) -> Output {
    glean().arg("--dir").arg(dir).args(args).output().unwrap()
}

fn run_with_stdin(dir: &Path, args: &[&str], stdin_data: &str) -> Output {
    let mut child = glean()
        .arg("--dir")
        .arg(dir)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .as_mut()
        .unwrap()
        .write_all(stdin_data.as_bytes())
        .unwrap();
    child.wait_with_output().unwrap()
}

fn stdout(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).into_owned()
}

fn stderr(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}

fn undo_entries(dir: &Path) -> Vec<serde_json::Value> {
    let o = run(dir, &["undo", "--list", "--json"]);
    assert!(o.status.success(), "undo --list failed: {}", stderr(&o));
    serde_json::from_str(&stdout(&o)).unwrap()
}

#[test]
fn note_set_batch_from_file_handles_commas_tabs_quotes_prints_replaced_and_undoes_in_one_step() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = make_books(tmp.path());
    let feb_before = std::fs::read_to_string(dir.join("2026/02-february.journal")).unwrap();
    let mar_before = std::fs::read_to_string(dir.join("2026/03-march.journal")).unwrap();

    let batch_path = tmp.path().join("notes.jsonl");
    let jsonl = format!(
        "{{\"id\":\"{ID1}\",\"note\":\"Cake, \\\"frosting\\\", candles\"}}\n\
         \n\
         {{\"id\":\"{ID2}\",\"note\":\"milk, eggs\\t\\\"organic\\\" loaf\"}}\n\
         {{\"id\":\"{ID3}\",\"note\":\"Paint, rollers, \\\"eggshell\\\" finish\"}}\n"
    );
    std::fs::write(&batch_path, &jsonl).unwrap();

    let o = run(
        &dir,
        &["note", "set", "--from-file", batch_path.to_str().unwrap()],
    );
    assert!(
        o.status.success(),
        "batch note set failed:\nstdout: {}\nstderr: {}",
        stdout(&o),
        stderr(&o)
    );

    let err = stderr(&o);
    assert!(
        err.contains("Replaced: Old memo, keep?"),
        "must print replaced note on stderr: {err}"
    );
    assert!(
        err.contains("Undo: glean undo"),
        "must mention undo on stderr: {err}"
    );

    let show1 = run(&dir, &["note", "show", ID1]);
    assert!(show1.status.success(), "{}", stderr(&show1));
    assert_eq!(stdout(&show1).trim(), "Cake, \"frosting\", candles");

    let show2 = run(&dir, &["note", "show", ID2]);
    assert!(show2.status.success(), "{}", stderr(&show2));
    // Tabs are sanitized to spaces by journal sanitization, while commas and quotes stay verbatim.
    assert_eq!(stdout(&show2).trim(), "milk, eggs \"organic\" loaf");

    let show3 = run(&dir, &["note", "show", ID3]);
    assert!(show3.status.success(), "{}", stderr(&show3));
    assert_eq!(stdout(&show3).trim(), "Paint, rollers, \"eggshell\" finish");

    // Whole batch must be recorded as a single undo entry.
    let history = undo_entries(&dir);
    assert_eq!(
        history.len(),
        1,
        "expected exactly 1 undo step, got: {history:?}"
    );

    // One undo puts all three notes across both monthly files back.
    let u = run(&dir, &["undo"]);
    assert!(u.status.success(), "undo failed: {}", stderr(&u));
    assert_eq!(
        std::fs::read_to_string(dir.join("2026/02-february.journal")).unwrap(),
        feb_before
    );
    assert_eq!(
        std::fs::read_to_string(dir.join("2026/03-march.journal")).unwrap(),
        mar_before
    );
}

#[test]
fn note_set_batch_from_stdin_works_and_undoes_in_one_step() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = make_books(tmp.path());
    let feb_before = std::fs::read_to_string(dir.join("2026/02-february.journal")).unwrap();
    let mar_before = std::fs::read_to_string(dir.join("2026/03-march.journal")).unwrap();

    let jsonl = format!(
        "{{\"id\":\"{ID1}\",\"note\":\"From stdin, \\\"quoted\\\"\"}}\n\
         {{\"id\":\"{ID2}\",\"note\":\"Tab\\tseparated, values\"}}\n"
    );

    let o = run_with_stdin(&dir, &["note", "set", "--from-file", "-"], &jsonl);
    assert!(
        o.status.success(),
        "stdin batch failed:\nstdout: {}\nstderr: {}",
        stdout(&o),
        stderr(&o)
    );
    assert!(stderr(&o).contains("Replaced: Old memo, keep?"), "{}", stderr(&o));

    let show1 = run(&dir, &["note", "show", ID1]);
    assert_eq!(stdout(&show1).trim(), "From stdin, \"quoted\"");
    let show2 = run(&dir, &["note", "show", ID2]);
    assert_eq!(stdout(&show2).trim(), "Tab separated, values");

    assert_eq!(undo_entries(&dir).len(), 1);
    let u = run(&dir, &["undo"]);
    assert!(u.status.success(), "{}", stderr(&u));
    assert_eq!(
        std::fs::read_to_string(dir.join("2026/02-february.journal")).unwrap(),
        feb_before
    );
    assert_eq!(
        std::fs::read_to_string(dir.join("2026/03-march.journal")).unwrap(),
        mar_before
    );
}

#[test]
fn note_set_batch_dry_run_previews_without_writing_or_recording_undo() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = make_books(tmp.path());
    let feb_before = std::fs::read_to_string(dir.join("2026/02-february.journal")).unwrap();
    let mar_before = std::fs::read_to_string(dir.join("2026/03-march.journal")).unwrap();

    let jsonl = format!(
        "{{\"id\":\"{ID1}\",\"note\":\"Preview replacement\"}}\n\
         {{\"id\":\"{ID2}\",\"note\":\"Preview new note\"}}\n"
    );

    let o = run_with_stdin(
        &dir,
        &["note", "set", "--from-file", "-", "--dry-run"],
        &jsonl,
    );
    assert!(
        o.status.success(),
        "dry-run failed:\nstdout: {}\nstderr: {}",
        stdout(&o),
        stderr(&o)
    );
    let combined = format!("{}\n{}", stdout(&o), stderr(&o));
    assert!(
        combined.contains("Old memo, keep?"),
        "dry-run must preview replaced note: {combined}"
    );
    assert!(
        combined.contains("Preview replacement") && combined.contains("Preview new note"),
        "dry-run must preview new notes: {combined}"
    );
    assert!(
        combined.contains("--dry-run"),
        "dry-run must say nothing was written: {combined}"
    );

    assert_eq!(
        std::fs::read_to_string(dir.join("2026/02-february.journal")).unwrap(),
        feb_before
    );
    assert_eq!(
        std::fs::read_to_string(dir.join("2026/03-march.journal")).unwrap(),
        mar_before
    );
    assert!(
        !dir.join(".glean/undo").exists(),
        "dry-run must not create undo history"
    );
}

#[test]
fn note_set_batch_rejects_unknown_id_names_line_and_changes_nothing() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = make_books(tmp.path());
    let feb_before = std::fs::read_to_string(dir.join("2026/02-february.journal")).unwrap();
    let mar_before = std::fs::read_to_string(dir.join("2026/03-march.journal")).unwrap();

    let jsonl = format!(
        "{{\"id\":\"{ID1}\",\"note\":\"First valid\"}}\n\
         \n\
         {{\"id\":\"{UNKNOWN_ID}\",\"note\":\"Bad id on line 3\"}}\n\
         {{\"id\":\"{ID2}\",\"note\":\"Later valid\"}}\n"
    );
    let o = run_with_stdin(&dir, &["note", "set", "--from-file", "-"], &jsonl);
    assert!(!o.status.success(), "unknown id must fail");
    let err = stderr(&o);
    assert!(err.contains("line 3"), "must report 1-based line 3: {err}");
    assert!(err.contains(UNKNOWN_ID), "must name the unknown id: {err}");

    assert_eq!(
        std::fs::read_to_string(dir.join("2026/02-february.journal")).unwrap(),
        feb_before
    );
    assert_eq!(
        std::fs::read_to_string(dir.join("2026/03-march.journal")).unwrap(),
        mar_before
    );
}

#[test]
fn note_set_batch_rejects_duplicate_id_names_line_and_changes_nothing() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = make_books(tmp.path());
    let feb_before = std::fs::read_to_string(dir.join("2026/02-february.journal")).unwrap();
    let mar_before = std::fs::read_to_string(dir.join("2026/03-march.journal")).unwrap();

    let jsonl = format!(
        "{{\"id\":\"{ID1}\",\"note\":\"First\"}}\n\
         {{\"id\":\"{ID2}\",\"note\":\"Second\"}}\n\
         {{\"id\":\"{ID1}\",\"note\":\"Repeated on line 3\"}}\n"
    );
    let o = run_with_stdin(&dir, &["note", "set", "--from-file", "-"], &jsonl);
    assert!(!o.status.success(), "duplicate id must fail");
    let err = stderr(&o);
    assert!(err.contains("line 3"), "must report line 3: {err}");
    assert!(err.contains(ID1), "must name duplicated id: {err}");

    assert_eq!(
        std::fs::read_to_string(dir.join("2026/02-february.journal")).unwrap(),
        feb_before
    );
    assert_eq!(
        std::fs::read_to_string(dir.join("2026/03-march.journal")).unwrap(),
        mar_before
    );
}

#[test]
fn note_set_batch_rejects_empty_and_whitespace_notes_names_line_and_changes_nothing() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = make_books(tmp.path());
    let feb_before = std::fs::read_to_string(dir.join("2026/02-february.journal")).unwrap();
    let mar_before = std::fs::read_to_string(dir.join("2026/03-march.journal")).unwrap();

    for empty_note in ["", "   \\t  "] {
        let jsonl = format!(
            "{{\"id\":\"{ID1}\",\"note\":\"Valid line 1\"}}\n\
             {{\"id\":\"{ID2}\",\"note\":\"{empty_note}\"}}\n\
             {{\"id\":\"{ID3}\",\"note\":\"Valid line 3\"}}\n"
        );
        let o = run_with_stdin(&dir, &["note", "set", "--from-file", "-"], &jsonl);
        assert!(!o.status.success(), "empty note {empty_note:?} must fail");
        let err = stderr(&o);
        assert!(err.contains("line 2"), "must report line 2: {err}");
        assert!(
            err.contains("note clear"),
            "must point at note clear: {err}"
        );
        assert_eq!(
            std::fs::read_to_string(dir.join("2026/02-february.journal")).unwrap(),
            feb_before
        );
        assert_eq!(
            std::fs::read_to_string(dir.join("2026/03-march.journal")).unwrap(),
            mar_before
        );
    }
}

#[test]
fn note_set_batch_rejects_malformed_json_names_line_and_changes_nothing() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = make_books(tmp.path());
    let feb_before = std::fs::read_to_string(dir.join("2026/02-february.journal")).unwrap();
    let mar_before = std::fs::read_to_string(dir.join("2026/03-march.journal")).unwrap();

    let jsonl = format!(
        "{{\"id\":\"{ID1}\",\"note\":\"Valid\"}}\n\
         {{not valid json\n\
         {{\"id\":\"{ID2}\",\"note\":\"Also valid\"}}\n"
    );
    let o = run_with_stdin(&dir, &["note", "set", "--from-file", "-"], &jsonl);
    assert!(!o.status.success(), "malformed json must fail");
    let err = stderr(&o);
    assert!(err.contains("line 2"), "must report line 2: {err}");

    assert_eq!(
        std::fs::read_to_string(dir.join("2026/02-february.journal")).unwrap(),
        feb_before
    );
    assert_eq!(
        std::fs::read_to_string(dir.join("2026/03-march.journal")).unwrap(),
        mar_before
    );
}

#[test]
fn note_set_batch_200_notes_saves_in_one_undo_step_and_one_undo_restores_all() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("books200");
    std::fs::create_dir_all(dir.join("2026")).unwrap();
    std::fs::write(dir.join("glean.toml"), TOML).unwrap();

    let months = [
        ("01-january.journal", "01"),
        ("02-february.journal", "02"),
        ("03-march.journal", "03"),
        ("04-april.journal", "04"),
    ];
    let mut batch_lines = Vec::with_capacity(200);
    let mut originals = Vec::new();

    for (m_idx, (fname, mm)) in months.iter().enumerate() {
        let mut text = String::new();
        for i in 0..50usize {
            let seq = m_idx * 50 + i + 1;
            let day = (i % 28) + 1;
            let id = format!("20000000-0000-4000-8000-{seq:012}");
            let prior = if i < 5 {
                format!("    ; glean-notes: Prior note #{seq}\n")
            } else {
                String::new()
            };
            text.push_str(&format!(
                "2026-{mm}-{day:02} ! Synthetic Merchant {seq}\n\
                 \x20   ; glean-id: {id}\n\
                 {prior}\
                 \x20   expenses:uncategorized                $15.00\n\
                 \x20   assets:checking:sample-bank          -$15.00\n\n"
            ));
            let note = format!("Batch note #{seq}, \"item\"\tcol");
            batch_lines.push(
                serde_json::json!({"id": id, "note": note}).to_string(),
            );
        }
        let path = dir.join("2026").join(fname);
        std::fs::write(&path, &text).unwrap();
        originals.push((path, text));
    }

    let batch_path = tmp.path().join("batch200.jsonl");
    std::fs::write(&batch_path, batch_lines.join("\n") + "\n").unwrap();

    let o = run(
        &dir,
        &["note", "set", "--from-file", batch_path.to_str().unwrap()],
    );
    assert!(
        o.status.success(),
        "200-note batch failed:\nstdout: {}\nstderr: {}",
        stdout(&o),
        stderr(&o)
    );
    let err = stderr(&o);
    assert!(err.contains("Replaced: Prior note #1"), "missing replaced note");
    assert!(err.contains("Replaced: Prior note #155"), "missing replaced note");

    // Verify all 200 notes exist in export JSON.
    let exp = run(&dir, &["export", "--format", "json"]);
    assert!(exp.status.success(), "{}", stderr(&exp));
    let txs: Vec<serde_json::Value> = serde_json::from_str(&stdout(&exp)).unwrap();
    assert_eq!(txs.len(), 200);
    for tx in &txs {
        let note = tx["notes"].as_str().unwrap_or("");
        assert!(
            note.starts_with("Batch note #") && note.contains(", \"item\" col"),
            "unexpected note on {}: {note:?}",
            tx["id"]
        );
    }

    // Exactly one undo entry for all 200 notes.
    assert_eq!(undo_entries(&dir).len(), 1);

    // One undo puts all 4 journal files (all 200 transactions) back byte-for-byte.
    let u = run(&dir, &["undo"]);
    assert!(u.status.success(), "undo failed: {}", stderr(&u));
    for (path, orig) in &originals {
        assert_eq!(
            std::fs::read_to_string(path).unwrap(),
            *orig,
            "file {} was not restored byte-for-byte",
            path.display()
        );
    }
}

#[test]
fn note_set_batch_empty_input_is_noop() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = make_books(tmp.path());
    let feb_before = std::fs::read_to_string(dir.join("2026/02-february.journal")).unwrap();

    let o = run_with_stdin(&dir, &["note", "set", "--from-file", "-"], "\n   \n");
    assert!(o.status.success(), "{}", stderr(&o));
    assert_eq!(
        std::fs::read_to_string(dir.join("2026/02-february.journal")).unwrap(),
        feb_before
    );
    assert!(!dir.join(".glean/undo").exists());
}

#[test]
fn note_set_rejects_conflicting_positional_and_from_file() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = make_books(tmp.path());
    let batch_path = tmp.path().join("notes.jsonl");
    std::fs::write(&batch_path, format!("{{\"id\":\"{ID1}\",\"note\":\"x\"}}\n")).unwrap();

    let o = run(
        &dir,
        &[
            "note",
            "set",
            ID1,
            "positional",
            "--from-file",
            batch_path.to_str().unwrap(),
        ],
    );
    assert_eq!(o.status.code(), Some(2), "expected clap usage error");
}

#[test]
fn note_set_single_dry_run_previews_without_writing() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = make_books(tmp.path());
    let feb_before = std::fs::read_to_string(dir.join("2026/02-february.journal")).unwrap();

    let o = run(&dir, &["note", "set", ID1, "Preview single", "--dry-run"]);
    assert!(o.status.success(), "{}", stderr(&o));
    assert!(stderr(&o).contains("Would replace: Old memo, keep?"), "{}", stderr(&o));
    assert!(stdout(&o).contains("--dry-run"), "{}", stdout(&o));
    assert_eq!(
        std::fs::read_to_string(dir.join("2026/02-february.journal")).unwrap(),
        feb_before
    );
    assert!(!dir.join(".glean/undo").exists());
}
