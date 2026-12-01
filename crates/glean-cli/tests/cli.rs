//! CLI-surface tests, each named after the report id it pins.
//!
//! These drive the built `glean` binary rather than calling a library function,
//! because every bug here lives somewhere only a real process shows: which
//! `--dir` clap actually hands the subcommand, the signal disposition the
//! process inherits, and the exact bytes a command writes to stdout.

use std::path::{Path, PathBuf};
use std::process::Command;

/// A fresh `Command` for the binary this crate builds.
fn glean() -> Command {
    Command::new(env!("CARGO_BIN_EXE_glean"))
}

/// The smallest data directory `GleanStore::from_dir` accepts: a `glean.toml`
/// and one journal under `2026/`.
fn data_dir(parent: &Path, name: &str, journal: &str) -> PathBuf {
    let dir = parent.join(name);
    std::fs::create_dir_all(dir.join("2026")).unwrap();
    std::fs::write(
        dir.join("glean.toml"),
        "\
[tithing]
base_accounts = [\"income:salary\"]
exclude_accounts = []
rate = 0.10

[sync]
journal_dir = \".\"
cache_path = \":memory:\"
",
    )
    .unwrap();
    std::fs::write(dir.join("2026").join("03-march.journal"), journal).unwrap();
    dir
}

/// One reviewed salary transaction — the only number `status` needs.
fn salary_journal(id_suffix: &str, amount: &str) -> String {
    format!(
        "\
2026-03-01 * Sample Employer Payroll
    ; glean-id: 10000000-0000-4000-8000-0000000000{id_suffix}
    ; glean-reviewed: true
    assets:checking:sample-bank            ${amount}
    income:salary                   -${amount}
"
    )
}

fn stdout_of(out: &std::process::Output) -> String {
    String::from_utf8_lossy(&out.stdout).into_owned()
}

/// The one line of `status` output starting with `label`.
fn line_starting(text: &str, label: &str) -> String {
    text.lines()
        .find(|l| l.starts_with(label))
        .unwrap_or_else(|| panic!("no {label:?} line in:\n{text}"))
        .to_string()
}

// ── `B:B-12` — the top-level `--dir` must select the household ───────────────
//
// It was declared, accepted by clap, and then dropped: every subcommand
// destructured its own `dir` (default ".") and `args.dir` reached only the TUI.
// So `glean --dir houseA status` reported — and `categorize` rewrote — whatever
// household the shell happened to be standing in.

/// Two valid data dirs whose salaries differ, returned as (tmp, houseA, houseB).
fn two_households() -> (tempfile::TempDir, PathBuf, PathBuf) {
    let tmp = tempfile::tempdir().unwrap();
    let house_a = data_dir(tmp.path(), "houseA", &salary_journal("a1", "5000.00"));
    let house_b = data_dir(tmp.path(), "houseB", &salary_journal("b1", "9999.00"));  // made-up amount
    (tmp, house_a, house_b)
}

#[test]
fn b_12_top_level_dir_selects_the_household() {
    let (_tmp, house_a, house_b) = two_households();
    let out = glean()
        .current_dir(&house_b)
        .args(["--dir", house_a.to_str().unwrap(), "status", "--month", "2026-03"])
        .output()
        .unwrap();
    assert!(out.status.success(), "status failed: {}", String::from_utf8_lossy(&out.stderr));
    let income = line_starting(&stdout_of(&out), "Income");
    assert!(
        income.contains("5000.00"),
        "`--dir houseA` must report houseA's income, not the cwd's; got {income:?}",
    );
}

#[test]
fn b_12_dir_after_the_subcommand_still_parses() {
    let (_tmp, house_a, house_b) = two_households();
    let out = glean()
        .current_dir(&house_b)
        .args(["status", "--dir", house_a.to_str().unwrap(), "--month", "2026-03"])
        .output()
        .unwrap();
    assert!(out.status.success(), "status failed: {}", String::from_utf8_lossy(&out.stderr));
    let income = line_starting(&stdout_of(&out), "Income");
    assert!(
        income.contains("5000.00"),
        "the flag must keep working after the subcommand; got {income:?}",
    );
}

#[test]
fn b_12_glean_dir_env_selects_the_household() {
    let (_tmp, house_a, house_b) = two_households();
    let out = glean()
        .current_dir(&house_b)
        .env("GLEAN_DIR", &house_a)
        .args(["status", "--month", "2026-03"])
        .output()
        .unwrap();
    assert!(out.status.success(), "status failed: {}", String::from_utf8_lossy(&out.stderr));
    let income = line_starting(&stdout_of(&out), "Income");
    assert!(
        income.contains("5000.00"),
        "GLEAN_DIR must select the household; got {income:?}",
    );
}

// ── `B:B-19` — a closed pipe must kill the process, not panic it ─────────────
//
// Rust's runtime sets SIGPIPE to SIG_IGN, so the first `println!` after the
// reader goes away returned EPIPE, `print!` panicked, and `glean export | head`
// printed a stack trace with a rustc build path in it and exited 101. The shell
// idioms this output exists for want the conventional 141 (128 + SIGPIPE).

/// A journal large enough that its CSV export cannot fit in a 64 KiB pipe
/// buffer — `n` transactions become `2n` CSV rows of roughly 110 bytes each.
fn big_journal(n: usize) -> String {
    let mut s = String::with_capacity(n * 220);
    for i in 0..n {
        s.push_str(&format!(
            "\
2026-03-01 * Payee number {i} with a comfortably long description
    ; glean-id: 00000000-0000-4000-a000-{i:012}
    ; glean-reviewed: true
    expenses:food:groceries            $10.50
    liabilities:credit:chase-sapphire  -$10.50

"
        ));
    }
    s
}

#[cfg(unix)]
#[test]
fn b_19_export_into_a_closed_pipe_dies_by_sigpipe() {
    use std::io::Read;
    use std::os::unix::process::ExitStatusExt;
    use std::process::Stdio;

    /// `libc::SIGPIPE`, spelled out so this test compiles without the dependency.
    const SIGPIPE: i32 = 13;

    let tmp = tempfile::tempdir().unwrap();
    let dir = data_dir(tmp.path(), "house", &big_journal(2_000));

    let mut child = glean()
        .args(["export", "--dir", dir.to_str().unwrap(), "--year", "2026"])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();

    // This is `| head -c1`: take one byte, then close the read end while the
    // writer still has hundreds of kilobytes to go.
    let mut out = child.stdout.take().unwrap();
    let mut one = [0u8; 1];
    out.read_exact(&mut one).expect("export must write something");
    drop(out);

    let status = child.wait().unwrap();
    assert_eq!(
        status.signal(),
        Some(SIGPIPE),
        "a closed pipe must kill export by SIGPIPE (shell exit 141), not panic it \
         (exit {:?})",
        status.code(),
    );
}

// ── `A:A-EXPORT-1` — the CLI must export through the shared, safe writer ─────
//
// `glean-cli` carried its own `print_csv`/`csv_field`: no formula
// neutralization, quoting only on `,`/`"`/`\n` (never `\r`), and no `Tags`/`ID`
// columns. `glean_core::export::transactions_to_csv` — the one ADR-0005 names,
// already used by the GUI — does all three. The CSV a user is most likely to
// open in Excel was the one surface that skipped the defence.
//
// The shared writer initially had no `Reviewed` column, which the CLI's own
// writer did carry; it is the last column of the shared row now, so the CLI
// export neither loses that signal nor moves any other column.

/// A payee an importer really can put in a journal: a formula trigger, a comma
/// and an embedded quote, all in one field.
const HOSTILE_PAYEE: &str = r#"=cmd|' /C calc'!A1, "boom""#;

#[test]
fn a_export_1_cli_csv_is_the_shared_neutralizing_writer() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = data_dir(
        tmp.path(),
        "house",
        &format!(
            "\
2026-03-05 * {HOSTILE_PAYEE}
    ; glean-id: 00000000-0000-4000-a000-0000000000e1
    ; glean-reviewed: true
    expenses:food:groceries          $50.00
    assets:checking:sample-bank           -$50.00
"
        ),
    );

    let out = glean()
        .args(["export", "--dir", dir.to_str().unwrap(), "--year", "2026"])
        .output()
        .unwrap();
    assert!(out.status.success(), "export failed: {}", String::from_utf8_lossy(&out.stderr));
    let printed = stdout_of(&out);

    assert_eq!(
        printed.lines().next(),
        Some("Date,Payee,Amount,Account,Currency,Tags,ID,Reviewed,Money in/out"),
        "the CLI must print the shared header, Tags, ID and Reviewed included",
    );
    assert!(
        printed.lines().skip(1).all(|r| r.contains(",true,")),
        "the fixture is `glean-reviewed: true`, so every posting row must carry \
         the flag before the Money in/out column; got:\n{printed}",
    );
    assert!(
        printed.contains("\"'=cmd|' /C calc'!A1, \"\"boom\"\"\""),
        "the payee must be neutralized and RFC-4180 quoted; got:\n{printed}",
    );

    let store = glean_core::store::GleanStore::from_dir(&dir).unwrap();
    let transactions = store.export_transactions(Some(2026), None).unwrap();
    assert_eq!(
        printed,
        glean_core::export::transactions_to_csv(&transactions),
        "the CLI must emit exactly what the shared writer emits",
    );
}

// ── `A:A-MONEY-1` ≡ `C:C-16` — the savings rate is rounded, not truncated ────
//
// `{:>11.1}` on a `rust_decimal::Decimal` slices the digits rather than  made-up amount
// rounding them (artifact `A:A-ART-2`), so the bias was always downward and the
// month a household saved all but forty cents read 99.9 %. The tithing line one  made-up amount
// row down already did the right thing: `round_dp(1)` printed with `{:>11}`.

/// A month with one salary and one grocery bill, in a fresh data directory.
fn month_of(parent: &Path, name: &str, income: &str, expense: &str) -> PathBuf {
    data_dir(
        parent,
        name,
        &format!(
            "\
2026-03-01 * Sample Employer Payroll
    ; glean-id: 00000000-0000-4000-a000-0000000000f1
    ; glean-reviewed: true
    assets:checking:sample-bank            ${income}
    income:salary                   -${income}

2026-03-02 * Corner Grocery
    ; glean-id: 00000000-0000-4000-a000-0000000000f2
    ; glean-reviewed: true
    expenses:food:groceries          ${expense}
    assets:checking:sample-bank           -${expense}
"
        ),
    )
}

/// The `Savings Rate` line `glean status` prints for that month.
fn savings_rate_line(dir: &Path) -> String {
    let out = glean()
        .args(["status", "--dir", dir.to_str().unwrap(), "--month", "2026-03"])
        .output()
        .unwrap();
    assert!(out.status.success(), "status failed: {}", String::from_utf8_lossy(&out.stderr));
    line_starting(&stdout_of(&out), "Savings Rate")
}

#[test]
fn a_money_1_savings_rate_is_rounded_not_truncated() {
    let tmp = tempfile::tempdir().unwrap();

    // 999.60 / 1000.00 = 99.96 % — the case a household notices: it saved all  made-up amount
    // but forty cents and the truncating format called that 99.9 %.  made-up amount
    assert_eq!(
        savings_rate_line(&month_of(tmp.path(), "carry", "1000.00", "0.40")),
        "Savings Rate       100.0%",
    );

    // 123.60 / 1000.00 = 12.36 % — rounds up to 12.4 %, truncates to 12.3 %.  made-up amount
    assert_eq!(
        savings_rate_line(&month_of(tmp.path(), "boundary", "1000.00", "876.40")),  // made-up amount
        "Savings Rate        12.4%",  // made-up amount
    );
}

// ── `B:B-23` — the import preview's Date column must be one width ────────────
//
// The header padded "Date" with `{:<12}`, but the same `{:<12}` on the row
// below was applied to a `chrono::NaiveDate`, whose `Display` ignores the width
// (artifact `A:A-ART-9`). So every column after it sat two characters left of
// its header, in the one table a user reads before saying yes.

/// A glean-core test fixture by relative path. Integration tests run with the
/// crate root as cwd, so the fixtures live one crate over.
fn fixture(rel: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../glean-core/tests/sample")
        .join(rel)
}

#[test]
fn b_23_import_preview_date_column_matches_its_header() {
    use std::process::Stdio;

    let tmp = tempfile::tempdir().unwrap();
    let dir = data_dir(tmp.path(), "house", "");
    let csv = tmp.path().join("chase_checking.csv");
    std::fs::copy(fixture("import/chase_checking.csv"), &csv).unwrap();

    // stdin is /dev/null, so the import prints the preview and then refuses
    // to prompt (exit 2) — nothing is written.
    let out = glean()
        .args(["import", "--dir", dir.to_str().unwrap(), csv.to_str().unwrap()])
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2), "import: {}", String::from_utf8_lossy(&out.stderr));
    let printed = stdout_of(&out);

    let header = line_starting(&printed, "Date");
    let row = printed
        .lines()
        .find(|l| l.contains("EMPLOYER PAYROLL"))
        .unwrap_or_else(|| panic!("no PAYROLL row in:\n{printed}"))
        .to_string();

    assert_eq!(
        row.find("SAMPLE EMPLOYER"),
        header.find("Payee"),
        "the Payee column must start under its header:\n{header}\n{row}",
    );
    assert_eq!(
        row.find("3900.00").map(|i| i + "3900.00".len()),
        header.find("Money in/out").map(|i| i + "Money in/out".len()),
        "the amount column must end under its header:\n{header}\n{row}",
    );
}

/// The preview showed the category leg, so a paycheck read −3900.00 under
/// "Amount". It now shows the statement's own sign under a named column, and
/// the batch total as the account sees it.
#[test]
fn import_preview_shows_the_statements_sign_and_total() {
    use std::process::Stdio;
    let tmp = tempfile::tempdir().unwrap();
    let dir = data_dir(tmp.path(), "house", "");
    let csv = tmp.path().join("chase_checking.csv");
    std::fs::copy(fixture("import/chase_checking.csv"), &csv).unwrap();
    let out = glean()
        .args(["import", "--dir", dir.to_str().unwrap(), csv.to_str().unwrap()])
        .stdin(Stdio::null())
        .output()
        .unwrap();
    let printed = stdout_of(&out);
    let payroll = printed.lines().find(|l| l.contains("PAYROLL")).unwrap();
    assert!(payroll.contains(" 3900.00") && !payroll.contains("-3900.00"), "money in is +:\n{printed}");
    let grocery = printed.lines().find(|l| l.contains("CORNER GROCERY")).unwrap();
    assert!(grocery.contains("-85.00"), "money out is −:\n{printed}");
    let total = line_starting(&printed, "Total");
    assert!(total.contains("3685.00") && total.contains("assets:checking:chase"), "{total}");
}

/// Several files, or a folder, import as one summarised batch: a line per
/// file, one question, one undo.
#[test]
fn import_takes_a_folder_of_statements_as_one_batch() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = data_dir(tmp.path(), "house", "");
    let inbox = tmp.path().join("inbox");
    std::fs::create_dir_all(&inbox).unwrap();
    std::fs::copy(fixture("import/chase_checking.csv"), inbox.join("a.csv")).unwrap();
    std::fs::copy(fixture("import/amex.csv"), inbox.join("b.csv")).unwrap();
    std::fs::write(inbox.join("notes.txt"), "not a statement").unwrap();
    let out = glean()
        .args(["import", "--yes", "--dir", dir.to_str().unwrap(), inbox.to_str().unwrap()])
        .output()
        .unwrap();
    let printed = stdout_of(&out);
    assert!(out.status.success(), "{printed}\n{}", String::from_utf8_lossy(&out.stderr));
    assert!(printed.contains("a.csv") && printed.contains("b.csv") && !printed.contains("notes.txt"), "{printed}");
    assert!(printed.contains("from 2 file(s)"), "{printed}");

    // The same folder again: every row is already there.
    let again = glean()
        .args(["import", "--yes", "--dir", dir.to_str().unwrap(), inbox.join("a.csv").to_str().unwrap(), inbox.join("b.csv").to_str().unwrap()])
        .output()
        .unwrap();
    assert!(stdout_of(&again).contains("Nothing new to import."), "{}", stdout_of(&again));
}

// ── import off a terminal: refuse, don't read a pipe as "no" ───────────────

/// `glean import` without `--yes` read a pipe as "no", printed "Aborted." and
/// exited 0 — a script could not tell that nothing was imported. It now
/// refuses like every other prompt: exit 2, the fix on stderr, nothing written.
#[test]
fn import_without_yes_off_a_terminal_refuses_with_the_fix() {
    use std::process::Stdio;

    let tmp = tempfile::tempdir().unwrap();
    let dir = data_dir(tmp.path(), "house", "");
    let csv = tmp.path().join("chase_checking.csv");
    std::fs::copy(fixture("import/chase_checking.csv"), &csv).unwrap();
    let before = snapshot(&dir);

    let out = glean()
        .args(["import", "--dir", dir.to_str().unwrap(), csv.to_str().unwrap()])
        .stdin(Stdio::piped())
        .output()
        .unwrap();
    let err = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(2), "stderr: {err}");
    assert!(err.contains("refusing to prompt: stdin is not a terminal — pass --yes"), "{err}");
    assert!(!stdout_of(&out).contains("Aborted"), "a refusal is not a decline");
    assert_eq!(snapshot(&dir), before, "nothing written");
}

// ── an unknown CSV: one message with the fix in it ─────────────────────────

/// The CLI used to answer an unrecognized CSV with the file name three times
/// over an error chain and nothing to do about it. It now prints the header it
/// saw, what it needs, and the `[[import.custom_parser]]` block to add — and
/// that block, pasted as told, makes the same import work.
#[test]
fn unknown_csv_prints_the_header_and_the_block_that_fixes_it() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = data_dir(tmp.path(), "house", "");
    let csv = tmp.path().join("mycu.csv");
    std::fs::write(&csv, "Txn Date,Memo,Withdrawal,Deposit,Running Bal\n\
        03/01/2026,PAYROLL,,5000.00,5000.00\n03/02/2026,CORNER GROCERY,125.00,,4875.00\n").unwrap();
    let toml_before = std::fs::read_to_string(dir.join("glean.toml")).unwrap();

    let out = glean().args(["import", "--yes", "--dir", dir.to_str().unwrap(), csv.to_str().unwrap()])
        .output().unwrap();
    let err = String::from_utf8_lossy(&out.stderr).into_owned();
    assert_eq!(out.status.code(), Some(1), "{err}");
    assert!(err.contains("Header row: Txn Date, Memo, Withdrawal, Deposit, Running Bal"), "{err}");
    assert!(err.contains("[[import.custom_parser]]"), "{err}");
    assert!(err.contains("date_column = \"Txn Date\""), "{err}");
    assert!(err.contains("debit_column = \"Withdrawal\""), "{err}");
    assert!(err.contains("glean.toml"), "says where to put it:\n{err}");
    assert_eq!(err.matches("mycu.csv").count(), 1, "the file is named once:\n{err}");
    assert_eq!(std::fs::read_to_string(dir.join("glean.toml")).unwrap(), toml_before, "config untouched");

    // Paste the block as told; the same import now works.
    let start = err.find("[[import.custom_parser]]").unwrap();
    let end = err[start..].find("Then run").unwrap() + start;
    let block = &err[start..end];
    std::fs::write(dir.join("glean.toml"), format!("{toml_before}\n{block}")).unwrap();
    let out = glean().args(["import", "--yes", "--dir", dir.to_str().unwrap(), csv.to_str().unwrap()])
        .output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert!(stdout_of(&out).contains("Imported 2 transaction(s)"), "{}", stdout_of(&out));
}

// ── bare `glean amazon` ───────────────────────────────────────────────────

/// `glean amazon` with no action was a usage error (exit 2). Asking a
/// command group what it does is not a mistake: print its help, exit 0.
#[test]
fn bare_amazon_prints_its_help() {
    let out = glean().arg("amazon").output().unwrap();
    assert_eq!(out.status.code(), Some(0), "{}", String::from_utf8_lossy(&out.stderr));
    let printed = stdout_of(&out);
    assert!(printed.contains("import"), "lists its actions:\n{printed}");
    assert!(printed.contains("Usage: glean amazon"), "{printed}");
}

// ── glean undo ─────────────────────────────────────────────────────────────

/// Import the chase fixture with --yes; return (dir, batch id from stdout).
fn imported(tmp: &Path) -> (PathBuf, String) {
    let dir = data_dir(tmp, "house", "");
    let csv = tmp.join("chase_checking.csv");
    std::fs::copy(fixture("import/chase_checking.csv"), &csv).unwrap();
    let out = glean()
        .args(["import", "--yes", "--dir", dir.to_str().unwrap(), csv.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let printed = stdout_of(&out);
    let line = line_starting(&printed, "Batch ");
    let id = line.split_whitespace().nth(1).unwrap().to_string();
    assert!(line.contains("undo with: glean undo"), "the success line names the universal undo:\n{printed}");
    assert!(line.contains(&format!("glean undo --batch {id}")), "and the batch form for later:\n{printed}");
    (dir, id)
}

fn journals_text(dir: &Path) -> String {
    snapshot(dir).into_iter()
        .filter(|(p, _)| p.extension().is_some_and(|e| e == "journal"))
        .map(|(_, b)| String::from_utf8(b).unwrap())
        .collect()
}

#[test]
fn undo_takes_back_the_last_import_and_redo_puts_it_back() {
    let tmp = tempfile::tempdir().unwrap();
    let (dir, _id) = imported(tmp.path());
    let with_import = journals_text(&dir);
    assert!(with_import.contains("PAYROLL"));

    let out = glean().args(["undo", "--dir", dir.to_str().unwrap()]).output().unwrap();
    let printed = stdout_of(&out);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert!(printed.starts_with("Undid: Imported "), "says what it undid:\n{printed}");
    assert!(printed.contains("chase_checking.csv"), "names the source statement:\n{printed}");
    assert!(String::from_utf8_lossy(&out.stderr).contains("glean redo"), "names the way back");
    assert!(!journals_text(&dir).contains("PAYROLL"), "the batch is gone");

    let out = glean().args(["redo", "--dir", dir.to_str().unwrap()]).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert!(stdout_of(&out).starts_with("Redid: Imported "), "{}", stdout_of(&out));
    assert_eq!(journals_text(&dir), with_import, "redo restores the import byte for byte");
}

/// Everything the household owns in `dir`, without the undo history itself.
fn owned(dir: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    snapshot(dir).into_iter()
        .filter(|(p, _)| {
            let s = p.to_string_lossy();
            !s.contains(".glean/undo/") && !s.ends_with(".glean/lock")
        })
        .collect()
}

/// Item 5 / N-15: undo then redo of an import gives back the import exactly —
/// transactions, batch id, sidecar — and never deletes the statement copy in
/// the shared `../statements/` folder other journals reuse.
#[test]
fn redo_after_undoing_an_import_restores_it_exactly_and_the_shared_copy_stays() {
    let tmp = tempfile::tempdir().unwrap();
    let (dir, id) = imported(tmp.path());
    let d = dir.to_str().unwrap();
    let with_import = owned(&dir);
    let statements = tmp.path().join("statements");
    let copies = snapshot(&statements);
    assert_eq!(copies.len(), 1, "the import saved one statement copy");

    let out = glean().args(["undo", "--dir", d]).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert_eq!(snapshot(&statements), copies, "the shared copy is never deleted by undo");

    let out = glean().args(["redo", "--yes", "--dir", d]).output().unwrap();
    assert!(out.status.success(), "redo takes --yes like undo: {}", String::from_utf8_lossy(&out.stderr));
    assert_eq!(owned(&dir), with_import, "journal and sidecar are back byte for byte");
    assert!(journals_text(&dir).contains(&format!("glean-import-batch: {id}")));
    let out = glean().args(["undo", "--batch", &id, "--dir", d]).output().unwrap();
    assert!(out.status.success(), "the batch is findable again: {}", String::from_utf8_lossy(&out.stderr));
}

#[test]
fn undo_batch_removes_the_named_batch() {
    let tmp = tempfile::tempdir().unwrap();
    let (dir, id) = imported(tmp.path());
    let out = glean().args(["undo", "--batch", &id, "--yes", "--dir", dir.to_str().unwrap()]).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert!(!journals_text(&dir).contains("PAYROLL"));
}

#[test]
fn undo_batch_under_newer_changes_strips_just_that_batch_and_is_itself_undoable() {
    let tmp = tempfile::tempdir().unwrap();
    let (dir, id) = imported(tmp.path());
    let d = dir.to_str().unwrap();
    // A newer change on top of the import.
    let out = glean().args(["rule", "add", "ZZZ", "expenses:misc", "--dir", d]).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let toml_after_rule = std::fs::read_to_string(dir.join("glean.toml")).unwrap();

    let out = glean().args(["undo", "--batch", &id, "--dir", d]).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert!(stdout_of(&out).contains("Removed"), "{}", stdout_of(&out));
    assert!(!journals_text(&dir).contains("PAYROLL"));
    assert_eq!(std::fs::read_to_string(dir.join("glean.toml")).unwrap(), toml_after_rule,
        "the newer change is left alone");

    let out = glean().args(["undo", "--dir", d]).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert!(journals_text(&dir).contains("PAYROLL"), "the removal itself can be undone");
}

#[test]
fn undo_off_a_terminal_needs_no_yes_because_it_can_be_redone() {
    use std::process::Stdio;
    let tmp = tempfile::tempdir().unwrap();
    let (dir, _id) = imported(tmp.path());
    let out = glean().args(["undo", "--dir", dir.to_str().unwrap()])
        .stdin(Stdio::piped()).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert!(!journals_text(&dir).contains("PAYROLL"));
}

#[test]
fn undo_with_nothing_to_undo_or_an_unknown_batch_says_so() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = data_dir(tmp.path(), "house", "");
    let out = glean().args(["undo", "--dir", dir.to_str().unwrap()]).output().unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&out.stderr).contains("Nothing to undo"));
    let out = glean().args(["redo", "--dir", dir.to_str().unwrap()]).output().unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&out.stderr).contains("Nothing to redo"));

    let out = glean().args(["undo", "--batch", "nope", "--yes", "--dir", dir.to_str().unwrap()]).output().unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&out.stderr).contains("nope"), "names the id it could not find");
}

#[test]
fn undo_list_shows_the_history_newest_first_and_as_json() {
    let tmp = tempfile::tempdir().unwrap();
    let (dir, id) = imported(tmp.path());
    let d = dir.to_str().unwrap();
    glean().args(["rule", "add", "ZZZ", "expenses:misc", "--dir", d]).output().unwrap();
    glean().args(["undo", "--dir", d]).output().unwrap();

    let out = glean().args(["undo", "--list", "--json", "--dir", d]).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).expect("stdout is JSON");
    let list = v.as_array().unwrap();
    assert_eq!(list.len(), 2);
    assert!(list[0]["description"].as_str().unwrap().contains("ZZZ"), "newest first: {v}");
    assert_eq!(list[0]["undone"], true);
    assert_eq!(list[1]["import_batch"], id.as_str());
    assert_eq!(list[1]["undone"], false);

    let out = glean().args(["undo", "--list", "--dir", d]).output().unwrap();
    let printed = stdout_of(&out);
    assert!(printed.lines().nth(1).unwrap().contains("ZZZ"), "{printed}");
    assert!(printed.contains("undone"), "{printed}");
}

/// Every file under `dir` with its bytes, for "nothing was written" checks.
fn snapshot(dir: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() { stack.push(p) } else { out.push((p.clone(), std::fs::read(&p).unwrap())) }
        }
    }
    out.sort();
    out
}

// ── void / unvoid ──────────────────────────────────────────────────────────

fn pending_journal() -> String {
    "\
2026-03-01 * Sample Employer Payroll
    ; glean-id: 10000000-0000-4000-8000-000000000001
    assets:checking:sample-bank            $5000.00
    income:salary                   -$5000.00

2026-03-05 ! AUTOPAY PAYMENT - THANK YOU
    ; glean-id: 10000000-0000-4000-8000-000000000002
    liabilities:credit:sample-card          $200.00
    income:uncategorized            -$200.00

2026-03-06 ! AUTOPAY PAYMENT - THANK YOU
    ; glean-id: 10000000-0000-4000-8000-000000000003
    liabilities:credit:sample-card          $300.00
    income:uncategorized            -$300.00
".to_string()
}
const ID2: &str = "10000000-0000-4000-8000-000000000002";

fn income_of(dir: &Path) -> String {
    let out = glean().args(["--dir", dir.to_str().unwrap(), "status", "--month", "2026-03"]).output().unwrap();
    line_starting(&stdout_of(&out), "Income")
}

#[test]
fn void_by_id_removes_it_and_unvoid_restores_it() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = data_dir(tmp.path(), "h", &pending_journal());
    assert!(income_of(&dir).contains("5500.00"));

    let out = glean().args(["--dir", dir.to_str().unwrap(), "void", ID2]).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert!(stdout_of(&out).contains("Voided 1"), "{}", stdout_of(&out));
    assert!(stdout_of(&out).contains("Undo with: glean undo"), "must name the undo: {}", stdout_of(&out));
    assert!(income_of(&dir).contains("5300.00"));

    let out = glean().args(["--dir", dir.to_str().unwrap(), "unvoid", ID2]).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert!(income_of(&dir).contains("5500.00"));
}

/// hledger reads `expenses:food $12.50` (one space) as an account named that,  made-up amount
/// with no amount. glean refuses the line rather than read it differently —
/// and what the user sees must say where and how to fix it.
#[test]
fn a_one_space_posting_fails_the_load_naming_file_line_and_fix() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = data_dir(
        tmp.path(),
        "h",
        "2026-03-01 * Grocer\n    ; glean-id: 10000000-0000-4000-8000-000000000001\n    expenses:food $12.50\n    assets:checking  -$12.50\n",  // made-up amount
    );
    let out = glean().args(["--dir", dir.to_str().unwrap(), "status", "--month", "2026-03"]).output().unwrap();
    assert_eq!(out.status.code(), Some(1));
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("03-march.journal:3"), "names file and line: {err}");
    assert!(err.contains("two or more spaces") && err.contains("\"expenses:food  $12.50\""), "{err}");  // made-up amount
    assert!(!err.contains("panicked"), "{err}");
}

/// `glean unvoid A B` used to restore A and then exit 1 on B — reporting pure
/// failure after the journal had already changed. The bad id comes *last* here
/// because that is the order that exposed it.
#[test]
fn unvoid_multi_id_with_a_bad_id_last_writes_nothing() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = data_dir(tmp.path(), "h", &pending_journal());
    let journal = dir.join("2026").join("03-march.journal");
    let out = glean().args(["--dir", dir.to_str().unwrap(), "void", ID2]).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let before = std::fs::read(&journal).unwrap();

    const UNKNOWN: &str = "00000000-0000-4000-a000-00000000dead";
    // Unknown, and live-but-not-voided: both refused, both named, nothing written.
    for (bad, says) in [(UNKNOWN, "not found"), ("10000000-0000-4000-8000-000000000003", "not voided")] {
        let out = glean().args(["--dir", dir.to_str().unwrap(), "unvoid", ID2, bad]).output().unwrap();
        assert_eq!(out.status.code(), Some(1));
        let err = String::from_utf8_lossy(&out.stderr);
        assert!(err.contains(bad) && err.contains(says), "{err}");
        assert!(!stdout_of(&out).contains("Restored"), "{}", stdout_of(&out));
        assert_eq!(std::fs::read(&journal).unwrap(), before, "journal must be byte-identical");
    }
}

#[test]
fn unvoid_multi_id_restores_all() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = data_dir(tmp.path(), "h", &pending_journal());
    const ID3: &str = "10000000-0000-4000-8000-000000000003";
    let out = glean().args(["--dir", dir.to_str().unwrap(), "void", ID2, ID3]).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert!(income_of(&dir).contains("5000.00"));

    let out = glean().args(["--dir", dir.to_str().unwrap(), "unvoid", ID2, ID3]).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert!(stdout_of(&out).contains("Restored 2"), "{}", stdout_of(&out));
    assert!(income_of(&dir).contains("5500.00"));
    assert_eq!(std::fs::read_to_string(dir.join("2026").join("03-march.journal")).unwrap(), pending_journal());
}

#[test]
fn void_query_off_a_tty_refuses_with_exit_2_unless_yes() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = data_dir(tmp.path(), "h", &pending_journal());
    let out = glean().args(["--dir", dir.to_str().unwrap(), "void", "--query", "AUTOPAY"]).output().unwrap();
    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&out.stderr).contains("--yes"));
    assert!(income_of(&dir).contains("5500.00"), "nothing written");

    let out = glean().args(["--dir", dir.to_str().unwrap(), "void", "--query", "AUTOPAY", "--yes"]).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert!(stdout_of(&out).contains("Voided 2"));
    assert!(income_of(&dir).contains("5000.00"));
}

#[test]
fn void_of_reviewed_id_is_refused_without_force() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = data_dir(tmp.path(), "h", &pending_journal());
    let out = glean().args(["--dir", dir.to_str().unwrap(), "void", "10000000-0000-4000-8000-000000000001"]).output().unwrap();
    assert_eq!(out.status.code(), Some(1));
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("reviewed") && err.contains("--force"), "{err}");
    assert!(!err.contains("panicked") && !err.contains("src/"), "no stack trace: {err}");
}

#[test]
fn void_multi_id_with_a_reviewed_id_writes_nothing() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = data_dir(tmp.path(), "h", &pending_journal());
    let out = glean()
        .args(["--dir", dir.to_str().unwrap(), "void", ID2, "10000000-0000-4000-8000-000000000001"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("reviewed") && err.contains("--force"), "{err}");
    assert!(income_of(&dir).contains("5500.00"), "nothing was voided");
}

#[test]
fn void_list_json_is_an_array_with_snake_case_keys() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = data_dir(tmp.path(), "h", &pending_journal());
    glean().args(["--dir", dir.to_str().unwrap(), "void", ID2, "--reason", "dup of x"]).output().unwrap();
    let out = glean().args(["--dir", dir.to_str().unwrap(), "void", "--list", "--json"]).output().unwrap();
    assert!(out.status.success());
    let v: serde_json::Value = serde_json::from_str(&stdout_of(&out)).unwrap();
    let arr = v.as_array().unwrap();
    assert_eq!(arr.len(), 1);
    assert_eq!(arr[0]["id"], ID2);
    assert_eq!(arr[0]["reason"], "dup of x");
    assert_eq!(arr[0]["legacy"], false);
}

#[test]
fn void_help_leads_with_an_example() {
    let out = glean().args(["void", "--help"]).output().unwrap();
    let text = stdout_of(&out);
    let first_body_line = text.lines().find(|l| !l.trim().is_empty()).unwrap();
    assert!(text.contains("glean void --query"), "{text}");
    assert!(!first_body_line.starts_with("Usage:"), "example before usage: {text}");
}

// ── rule ───────────────────────────────────────────────────────────────────

fn rules_in(dir: &Path) -> String {
    std::fs::read_to_string(dir.join("glean.toml")).unwrap()
}

#[test]
fn rule_add_then_list_then_rm() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = data_dir(tmp.path(), "h", &salary_journal("a1", "1.00"));
    let d = dir.to_str().unwrap();

    let out = glean().args(["--dir", d, "rule", "add", "CORNER GROCERY", "expenses:food:groceries"]).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert!(rules_in(&dir).contains("payee_contains = \"CORNER GROCERY\""));

    let out = glean().args(["--dir", d, "rule", "list"]).output().unwrap();
    assert!(stdout_of(&out).contains("CORNER GROCERY") && stdout_of(&out).contains("expenses:food:groceries"));

    let out = glean().args(["--dir", d, "rule", "list", "--json"]).output().unwrap();
    let v: serde_json::Value = serde_json::from_str(&stdout_of(&out)).unwrap();
    assert_eq!(v.as_array().unwrap()[0]["payee_contains"], "CORNER GROCERY");

    let out = glean().args(["--dir", d, "rule", "rm", "CORNER GROCERY"]).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert!(!rules_in(&dir).contains("CORNER GROCERY"));
}

#[test]
fn rule_add_identical_is_refused_and_rm_ambiguous_lists_both() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = data_dir(tmp.path(), "h", &salary_journal("a1", "1.00"));
    let d = dir.to_str().unwrap();
    glean().args(["--dir", d, "rule", "add", "CORNER GROCERY", "expenses:food:groceries"]).output().unwrap();
    let out = glean().args(["--dir", d, "rule", "add", "CORNER GROCERY", "expenses:food:groceries"]).output().unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&out.stderr).contains("identical"));

    glean().args(["--dir", d, "rule", "add", "CORNER GROCERY", "expenses:shopping"]).output().unwrap();
    let out = glean().args(["--dir", d, "rule", "rm", "CORNER GROCERY"]).output().unwrap();
    assert_eq!(out.status.code(), Some(1));
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("expenses:food:groceries") && err.contains("expenses:shopping") && err.contains("--account"), "{err}");

    let out = glean().args(["--dir", d, "rule", "rm", "CORNER GROCERY", "--account", "expenses:shopping"]).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert!(rules_in(&dir).contains("expenses:food:groceries") && !rules_in(&dir).contains("expenses:shopping"));
}

#[test]
fn rule_rm_unknown_names_the_substring() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = data_dir(tmp.path(), "h", &salary_journal("a1", "1.00"));
    let out = glean().args(["--dir", dir.to_str().unwrap(), "rule", "rm", "NOPE"]).output().unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&out.stderr).contains("NOPE"));
}

// ── `--detect` under `--yes` ───────────────────────────────────────────────

/// A data dir holding one duplicate pair: one card payment, seen from both
/// statements, **both copies reviewed** (`*`).
fn dup_dir(parent: &Path, name: &str) -> PathBuf {
    let dir = parent.join(name);
    std::fs::create_dir_all(dir.join("2026")).unwrap();
    std::fs::write(
        dir.join("glean.toml"),
        "\
[tithing]
base_accounts = [\"income:salary\"]
exclude_accounts = []
rate = 0.10

[sync]
journal_dir = \".\"
cache_path = \":memory:\"

[import.accounts]
\"chase-checking\" = \"assets:checking:sample-bank\"
\"amex\" = \"liabilities:credit:sample-card\"
",
    )
    .unwrap();
    std::fs::write(
        dir.join("2026").join("03-march.journal"),
        "\
2026-03-01 * PAYMENT TO AMEX
    ; glean-id: 00000000-0000-4000-a000-00000000000a
    ; glean-import-source: chase-checking-csv
    ; glean-import-file: /s/chase.csv
    liabilities:credit:sample-card          $500.00
    assets:checking:sample-bank           -$500.00

2026-03-02 * AUTOPAY PAYMENT - THANK YOU
    ; glean-id: 00000000-0000-4000-a000-00000000000b
    ; glean-import-source: amex-csv
    ; glean-import-file: /s/amex.csv
    liabilities:credit:sample-card          $500.00
    assets:checking:sample-bank           -$500.00
",
    )
    .unwrap();
    dir
}

/// `void_duplicate` may bypass the reviewed guard because the interactive
/// preview plus `[y/N]` (CLI) or the per-pair button (GUI) *is* the consent.
/// Under `--yes` there is no confirm and no per-pair granularity, so that
/// consent does not exist and the guard has to be honoured here.
#[test]
fn f2_detect_yes_skips_a_reviewed_void_side_until_force() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = dup_dir(tmp.path(), "h");
    let d = dir.to_str().unwrap();
    let journal = dir.join("2026").join("03-march.journal");

    let out = glean()
        .args(["--dir", d, "void", "--detect", "--year", "2026", "--yes"])
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let text = stdout_of(&out);
    assert!(text.contains("Skipped 1 pair"), "{text}");
    assert!(text.contains("--force"), "{text}");
    assert!(
        !std::fs::read_to_string(&journal).unwrap().contains("glean-void:"),
        "a reviewed void side must not be voided without --force"
    );

    let out = glean()
        .args(["--dir", d, "void", "--detect", "--year", "2026", "--yes", "--force"])
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert!(stdout_of(&out).contains("Voided 1"), "{}", stdout_of(&out));
    assert!(std::fs::read_to_string(&journal).unwrap().contains("glean-void:"));
}

/// A `survivor_recat` pair voids one copy AND rewrites the survivor's offset.
/// `glean unvoid` reverses only the first of those, so the summary must not
/// promise otherwise.
#[test]
fn f4_detect_says_unvoid_does_not_move_the_survivor_offset_back() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("h");
    std::fs::create_dir_all(dir.join("2026")).unwrap();
    std::fs::write(
        dir.join("glean.toml"),
        "\
[tithing]
base_accounts = [\"income:salary\"]
exclude_accounts = []
rate = 0.10

[sync]
journal_dir = \".\"
cache_path = \":memory:\"

[import.accounts]
\"chase-checking\" = \"assets:checking:sample-bank\"
\"amex\" = \"liabilities:credit:sample-card\"

[void]
keep_precedence = [\"liabilities:credit:sample-card\"]
",
    )
    .unwrap();
    let journal = dir.join("2026").join("03-march.journal");
    std::fs::write(
        &journal,
        "\
2026-03-01 ! PAYMENT TO AMEX
    ; glean-id: 00000000-0000-4000-a000-00000000000a
    ; glean-import-source: chase-checking-csv
    liabilities:credit:sample-card          $500.00
    assets:checking:sample-bank           -$500.00

2026-03-02 ! AUTOPAY PAYMENT - THANK YOU
    ; glean-id: 00000000-0000-4000-a000-00000000000b
    ; glean-import-source: amex-csv
    liabilities:credit:sample-card          $500.00
    income:uncategorized            -$500.00
",
    )
    .unwrap();

    let out = glean()
        .args(["--dir", dir.to_str().unwrap(), "void", "--detect", "--year", "2026", "--yes"])
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let text = stdout_of(&out);
    assert!(text.contains("Voided 1"), "{text}");
    assert!(text.contains("does not move the offset back"), "{text}");
    // The note is written with a `\` line continuation; pin the joined bytes,
    // or a stray indent could slip in unnoticed on either side of the seam.
    assert!(text.contains("(see the void marker); glean unvoid restores"), "{text}");

    let after = std::fs::read_to_string(&journal).unwrap();
    assert!(after.contains("survivor offset"), "the marker records the move:\n{after}");
}

// ── `--window` — configurable duplicate-detection window ───────────────────

/// A categorized bank-side transfer and a pending card-side copy, three days
/// apart — past the default 1-day window, inside an explicit 3.
fn window_dup_dir(parent: &Path, name: &str) -> PathBuf {
    let dir = parent.join(name);
    std::fs::create_dir_all(dir.join("2026")).unwrap();
    std::fs::write(
        dir.join("glean.toml"),
        "\
[tithing]
base_accounts = [\"income:salary\"]
exclude_accounts = []
rate = 0.10

[sync]
journal_dir = \".\"
cache_path = \":memory:\"

[import.accounts]
\"chase-checking\" = \"assets:checking:sample-bank\"
\"amex\" = \"liabilities:credit:sample-card\"
",
    )
    .unwrap();
    std::fs::write(
        dir.join("2026").join("03-march.journal"),
        "\
2026-03-01 * PAYMENT TO AMEX
    ; glean-id: 00000000-0000-4000-a000-00000000000a
    ; glean-import-source: chase-checking-csv
    ; glean-import-file: /s/chase.csv
    liabilities:credit:sample-card          $500.00
    assets:checking:sample-bank           -$500.00

2026-03-04 ! AUTOPAY PAYMENT - THANK YOU
    ; glean-id: 00000000-0000-4000-a000-00000000000b
    ; glean-import-source: amex-csv
    ; glean-import-file: /s/amex.csv
    liabilities:credit:sample-card          $500.00
    assets:checking:sample-bank           -$500.00
",
    )
    .unwrap();
    dir
}

#[test]
fn void_detect_window_flag_widens_the_search() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = window_dup_dir(tmp.path(), "h");
    let d = dir.to_str().unwrap();

    let out = glean()
        .args(["--dir", d, "void", "--detect", "--year", "2026", "--json"])
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert_eq!(
        stdout_of(&out).trim(), "[]",
        "3 days apart must miss the default 1-day window"
    );

    let out = glean()
        .args(["--dir", d, "void", "--detect", "--year", "2026", "--window", "3", "--json"])
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let v: serde_json::Value = serde_json::from_str(&stdout_of(&out)).unwrap();
    let arr = v.as_array().unwrap();
    assert_eq!(arr.len(), 1, "{v}");
    assert_ne!(arr[0]["keep_date"], arr[0]["void_date"], "{v}");

    // No --yes, off a non-terminal stdin: the preview prints and then the
    // confirm refuses (exit 2) — same shape as `void_query_off_a_tty_refuses...`.
    // The point of this call is the marker on the preview line, not the exit.
    let out = glean()
        .args(["--dir", d, "void", "--detect", "--year", "2026", "--window", "3"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2));
    // The bank side (assets) ranks above the card side (liabilities) by the
    // default precedence, so it is kept; the card side posts 3 days later,
    // hence a positive delta on the keep line.
    assert!(stdout_of(&out).contains("(Δ+3d)"), "{}", stdout_of(&out));
}

/// `--window`'s range is enforced by clap's own value parser (main.rs) before
/// the store is even opened, so an out-of-range value never reaches
/// `void_cmd::run` — a controller ruling after the range check was found to
/// run after `open(dir)?`, which meant a bad --window on an unreadable ledger
/// wrongly exited 1 instead of 2.
#[test]
fn void_detect_window_out_of_range_exits_2() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = window_dup_dir(tmp.path(), "h");
    let d = dir.to_str().unwrap();

    let out = glean()
        .args(["--dir", d, "void", "--detect", "--year", "2026", "--window", "40"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2));
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("0..=31"), "{err}");
}

/// `--window` without `--detect` is refused by clap (`requires = "detect"`)
/// before the command runs at all — widening the window is meaningless for
/// `--list`, `--query`, `--migrate` or a bare id.
#[test]
fn void_detect_window_without_detect_exits_2() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = window_dup_dir(tmp.path(), "h");
    let d = dir.to_str().unwrap();

    let out = glean()
        .args(["--dir", d, "void", "--list", "--window", "3"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2));
}

// ── note ───────────────────────────────────────────────────────────────────
//
// The GUI's Transactions screen could write a memo (`; glean-notes:`); the CLI
// could not, so a note made at the terminal meant hand-editing a journal.

fn journal_text(dir: &Path) -> String {
    std::fs::read_to_string(dir.join("2026").join("03-march.journal")).unwrap()
}

#[test]
fn note_writes_the_memo_to_the_journal_and_reads_it_back() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = data_dir(tmp.path(), "h", &pending_journal());
    let d = dir.to_str().unwrap();

    let out = glean().args(["--dir", d, "note", "set", ID2, "Delta Dental — Jan 16 visit"]).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert!(journal_text(&dir).contains("; glean-notes: Delta Dental — Jan 16 visit"), "{}", journal_text(&dir));

    let out = glean().args(["--dir", d, "note", "show", ID2]).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert_eq!(stdout_of(&out).trim(), "Delta Dental — Jan 16 visit");
}

#[test]
fn note_replacing_a_memo_names_the_old_one_so_it_can_be_put_back() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = data_dir(tmp.path(), "h", &pending_journal());
    let d = dir.to_str().unwrap();
    glean().args(["--dir", d, "note", "set", ID2, "first"]).output().unwrap();

    let out = glean().args(["--dir", d, "note", "set", ID2, "second"]).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("first"), "must name the replaced note: {err}");
    let text = journal_text(&dir);
    assert!(text.contains("; glean-notes: second") && !text.contains("glean-notes: first"), "{text}");
}

#[test]
fn note_on_an_unknown_id_fails_and_writes_nothing() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = data_dir(tmp.path(), "h", &pending_journal());
    let before = journal_text(&dir);
    let out = glean()
        .args(["--dir", dir.to_str().unwrap(), "note", "set", "00000000-0000-4000-a000-0000000000ff", "x"])
        .output().unwrap();
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("not found"), "{}", String::from_utf8_lossy(&out.stderr));
    assert_eq!(journal_text(&dir), before);
}

#[test]
fn note_show_with_a_stray_argument_is_rejected_and_writes_nothing() {
    // The reason read and write are separate verbs: an extra word after
    // `show` must be a usage error, never a silent overwrite.
    let tmp = tempfile::tempdir().unwrap();
    let dir = data_dir(tmp.path(), "h", &pending_journal());
    let d = dir.to_str().unwrap();
    glean().args(["--dir", d, "note", "set", ID2, "keep me"]).output().unwrap();
    let before = journal_text(&dir);

    let out = glean().args(["--dir", d, "note", "show", ID2, "oops"]).output().unwrap();
    assert_eq!(out.status.code(), Some(2), "clap usage error");
    assert_eq!(journal_text(&dir), before);
}

#[test]
fn note_clear_removes_the_memo_and_prints_it() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = data_dir(tmp.path(), "h", &pending_journal());
    let d = dir.to_str().unwrap();
    glean().args(["--dir", d, "note", "set", ID2, "gone soon"]).output().unwrap();

    let out = glean().args(["--dir", d, "note", "clear", ID2]).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert!(String::from_utf8_lossy(&out.stderr).contains("gone soon"));
    assert!(!journal_text(&dir).contains("gone soon"), "{}", journal_text(&dir));

    let out = glean().args(["--dir", d, "note", "show", ID2]).output().unwrap();
    assert_eq!(stdout_of(&out), "", "no note left to print");
}

#[test]
fn note_set_refuses_an_empty_note_and_points_at_clear() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = data_dir(tmp.path(), "h", &pending_journal());
    let out = glean().args(["--dir", dir.to_str().unwrap(), "note", "set", ID2, "  "]).output().unwrap();
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("note clear"));
}

// ── recategorize ───────────────────────────────────────────────────────────
//
// `categorize` only touches PENDING rows; the GUI could move a reviewed one,
// the CLI could not. Explicit ids are the consent, as with `void <ID>`.

const ID1: &str = "10000000-0000-4000-8000-000000000001";

#[test]
fn recategorize_moves_a_reviewed_transaction_and_names_the_undo() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = data_dir(tmp.path(), "h", &salary_journal("01", "5000.00"));
    let d = dir.to_str().unwrap();
    assert!(income_of(&dir).contains("5000.00"));

    let out = glean().args(["--dir", d, "recategorize", ID1, "--to", "expenses:health:medical"]).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("income:salary") && err.contains("expenses:health:medical"), "{err}");
    assert!(err.contains("Undo: glean undo"), "must name the undo: {err}");
    assert!(!err.contains("--to income:salary"), "the universal undo, not an inverse command: {err}");
    assert!(!income_of(&dir).contains("5000.00"), "no longer income");
    assert!(journal_text(&dir).contains("; glean-reviewed: true"), "stays reviewed");
}

#[test]
fn recategorize_with_one_unknown_id_writes_nothing() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = data_dir(tmp.path(), "h", &pending_journal());
    let before = journal_text(&dir);
    let out = glean()
        .args(["--dir", dir.to_str().unwrap(), "recategorize", ID2, "00000000-0000-4000-a000-0000000000ff", "--to", "expenses:x"])
        .output().unwrap();
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("not found"));
    assert_eq!(journal_text(&dir), before);
}

#[test]
fn recategorize_marks_a_pending_transaction_reviewed() {
    // Categorizing is deciding (as in `categorize`): the move clears `!`.
    let tmp = tempfile::tempdir().unwrap();
    let dir = data_dir(tmp.path(), "h", &pending_journal());
    let out = glean()
        .args(["--dir", dir.to_str().unwrap(), "recategorize", ID2, "--to", "liabilities:credit:sample-card"])
        .output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let text = journal_text(&dir);
    assert!(text.contains("2026-03-05 * AUTOPAY"), "{text}");
    assert!(text.contains("2026-03-06 ! AUTOPAY"), "the other one is untouched: {text}");
}

// ── approve ────────────────────────────────────────────────────────────────
//
// `recategorize`/`categorize` approve only entries with a category posting, and
// `review` is TTY-only. `approve <ID>…` is the by-id way to say "this is right as
// it stands" for transfers, splits and equity entries.

const ID3: &str = "10000000-0000-4000-8000-000000000003";
const ID_MISSING: &str = "00000000-0000-4000-a000-0000000000ff";

fn pending_transfer_split_journal() -> String {
    "\
2026-03-05 ! Move to savings
    ; glean-id: 10000000-0000-4000-8000-000000000002
    assets:savings:ally              $500.00
    assets:checking:sample-bank           -$500.00

2026-03-06 ! Opening balance
    ; glean-id: 10000000-0000-4000-8000-000000000003
    assets:checking:sample-bank           $1000.00
    equity:opening-balances        -$1000.00

2026-03-07 ! Corner Grocery
    ; glean-id: 10000000-0000-4000-8000-000000000004
    expenses:food                     $60.00
    expenses:household                $40.00
    liabilities:credit:sample-card         -$100.00
".to_string()
}

#[test]
fn approve_marks_transfer_equity_and_split_reviewed_and_touches_no_posting() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = data_dir(tmp.path(), "h", &pending_transfer_split_journal());
    let d = dir.to_str().unwrap();
    const ID4: &str = "10000000-0000-4000-8000-000000000004";
    let out = glean().args(["--dir", d, "approve", ID2, ID3, ID4]).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let all = format!("{}{}", stdout_of(&out), String::from_utf8_lossy(&out.stderr));
    for payee in ["Move to savings", "Opening balance", "Corner Grocery"] {
        assert!(all.contains(payee), "one line per transaction: {all}");
    }
    assert!(all.contains("glean undo"), "must name the undo: {all}");
    let text = journal_text(&dir);
    assert!(!text.contains(" ! "), "all approved: {text}");
    assert!(text.contains("equity:opening-balances"), "{text}");
    assert!(text.contains("$60.00") && text.contains("$40.00"), "split intact: {text}");

    // Goes through the universal undo log.
    let out = glean().args(["--dir", d, "undo"]).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert_eq!(journal_text(&dir), pending_transfer_split_journal());
}

#[test]
fn approve_with_one_unknown_id_writes_nothing() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = data_dir(tmp.path(), "h", &pending_journal());
    let before = journal_text(&dir);
    let out = glean().args(["--dir", dir.to_str().unwrap(), "approve", ID2, ID_MISSING]).output().unwrap();
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("not found"));
    assert_eq!(journal_text(&dir), before);
}

#[test]
fn recategorize_to_the_same_account_says_approved() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = data_dir(tmp.path(), "h", &pending_journal());
    let out = glean().args(["--dir", dir.to_str().unwrap(), "recategorize", ID2, "--to", "income:uncategorized"]).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let all = format!("{}{}", stdout_of(&out), String::from_utf8_lossy(&out.stderr));
    assert!(all.contains("approved"), "{all}");
    assert!(!all.contains("Recategorized 0"), "{all}");
    assert!(journal_text(&dir).contains("2026-03-05 * AUTOPAY"));
}

#[test]
fn recategorize_skipping_an_entry_with_no_category_names_approve() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = data_dir(tmp.path(), "h", &pending_transfer_split_journal());
    let out = glean().args(["--dir", dir.to_str().unwrap(), "recategorize", ID2, "--to", "expenses:x"]).output().unwrap();
    let all = format!("{}{}", stdout_of(&out), String::from_utf8_lossy(&out.stderr));
    assert!(all.contains("glean approve"), "{all}");
}

#[test]
fn add_with_a_long_account_writes_a_line_hledger_can_read() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = data_dir(tmp.path(), "h", &pending_journal());
    let long = "expenses:transportation:auto:fuel:electricity:ioniq5";
    let out = glean().args(["--dir", dir.to_str().unwrap(), "add", "--date", "2026-03-09", "--payee", "Charge",
        "--amount", "12.50", "--from", "assets:checking:sample-bank", "--category", long]).output().unwrap();  // made-up amount
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let text = journal_text(&dir);
    assert!(text.contains(&format!("{long}  $12.50")), "{text}");  // made-up amount
}

// ── First run (persona run 2026-10, R1/M-5) ─────────────────────────────────

#[test]
fn init_sets_up_a_journal_prints_next_steps_and_refuses_to_overwrite() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("books");
    let out = glean().args(["init"]).arg(&dir).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let text = stdout_of(&out);
    assert!(text.contains("glean.toml") && text.contains("tithing off"), "{text}");
    assert!(text.contains("accounts.journal"), "{text}");
    assert!(text.contains("import <statement.csv>"), "next steps:\n{text}");
    assert!(dir.join("glean.toml").is_file() && dir.join("accounts.journal").is_file());

    // The new folder opens.
    let st = glean().arg("--dir").arg(&dir).args(["status", "--json"]).output().unwrap();
    assert!(st.status.success(), "{}", String::from_utf8_lossy(&st.stderr));

    // A second init refuses and changes nothing.
    let before = std::fs::read(dir.join("glean.toml")).unwrap();
    let again = glean().args(["init"]).arg(&dir).output().unwrap();
    assert_eq!(again.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&again.stderr).contains("already exists"));
    assert_eq!(std::fs::read(dir.join("glean.toml")).unwrap(), before);
}

#[test]
fn init_with_tithing_and_a_folder_without_settings_points_at_init() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("giving");
    let out = glean().args(["init", "--tithing", "0.10"]).arg(&dir).output().unwrap();
    assert!(stdout_of(&out).contains("tithing on at 10%"), "{}", stdout_of(&out));
    let t = glean().arg("--dir").arg(&dir).args(["tithing", "--json"]).output().unwrap();
    let v: serde_json::Value = serde_json::from_slice(&t.stdout).unwrap();
    assert_eq!(v["off"], false);

    let empty = tmp.path().join("empty");
    std::fs::create_dir(&empty).unwrap();
    let st = glean().arg("--dir").arg(&empty).arg("status").output().unwrap();
    let err = String::from_utf8_lossy(&st.stderr);
    assert!(err.contains("not a glean journal yet") && err.contains("glean init"), "{err}");
}

// ── undo: paths typed relative to the shell, and --list --limit 0 ──────────

/// A conflict resolved with a path relative to the shell's directory is
/// recorded as the journal file it names, so `glean undo` can reverse it
/// (it used to be looked up against the journal dir and refused as
/// "deleted outside glean").
#[test]
fn a_conflict_resolved_by_a_relative_path_can_be_undone() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = data_dir(tmp.path(), "d", "2026-03-01 * A\n    expenses:x   $1.00\n    assets:y    -$1.00\n");
    let original = dir.join("2026/03-march.journal");
    std::fs::write(&original, "2026-03-01 * A\n    expenses:x   $1.00\n    assets:y    -$1.00\n").unwrap();
    let conflict = "d/2026/03-march.sync-conflict-20260301-120000-ABCDEFG.journal";
    std::fs::write(tmp.path().join(conflict), "2026-03-01 * B\n    expenses:x   $2.00\n    assets:y    -$2.00\n").unwrap();
    let before = snapshot(&dir).into_iter()
        .filter(|(p, _)| !p.to_string_lossy().contains(".glean/"))
        .collect::<Vec<_>>();

    let out = glean().current_dir(tmp.path())
        .args(["--dir", "d", "resolve-conflict", conflict, "--keep", "conflict"])
        .output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));

    let out = glean().current_dir(tmp.path()).args(["undo", "--dir", "d"]).output().unwrap();
    assert!(out.status.success(), "the resolution is undoable: {}", String::from_utf8_lossy(&out.stderr));
    let after = snapshot(&dir).into_iter()
        .filter(|(p, _)| !p.to_string_lossy().contains(".glean/"))
        .collect::<Vec<_>>();
    assert_eq!(after, before, "undo puts both copies back as they were");
}

#[test]
fn undo_list_limit_zero_lists_everything() {
    let tmp = tempfile::tempdir().unwrap();
    let (dir, _id) = imported(tmp.path());
    let d = dir.to_str().unwrap();
    glean().args(["rule", "add", "ZZZ", "expenses:misc", "--dir", d]).output().unwrap();
    let out = glean().args(["undo", "--list", "--limit", "0", "--dir", d]).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let printed = stdout_of(&out);
    assert!(!String::from_utf8_lossy(&out.stderr).contains("Nothing to undo yet"));
    assert_eq!(printed.lines().filter(|l| !l.starts_with("ID")).count(), 2, "both entries:\n{printed}");
}

// ── glean refile (leftovers item 2) ────────────────────────────────────────

#[test]
fn refile_is_a_dry_run_until_apply_and_undo_takes_it_back() {
    let tmp = tempfile::tempdir().unwrap();
    // March's file holding an April row, as an old import left it.
    let misfiled = format!(
        "{}\n2026-04-02 ! APRIL ROW\n    ; glean-id: 00000000-0000-4000-a000-0000000000b2\n    expenses:food  $7.00\n    assets:checking:sample-bank\n",
        salary_journal("b1", "100.00")
    );
    let dir = data_dir(tmp.path(), "home", &misfiled);
    let march = dir.join("2026/03-march.journal");

    // Off a terminal, without --apply: a list, and nothing written.
    let out = glean().args(["--dir", dir.to_str().unwrap(), "refile"]).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let text = stdout_of(&out);
    assert!(text.contains("Would move 1 transaction(s)"), "{text}");
    assert!(text.contains("2026/03-march.journal") && text.contains("2026/04-april.journal"), "{text}");
    assert!(String::from_utf8_lossy(&out.stderr).contains("glean refile --apply"));
    assert_eq!(std::fs::read_to_string(&march).unwrap(), misfiled);
    assert!(!dir.join("2026/04-april.journal").exists());

    let out = glean().args(["--dir", dir.to_str().unwrap(), "refile", "--json"]).output().unwrap();
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["total"], 1);
    assert_eq!(v["applied"], false);
    assert_eq!(v["moves"][0]["to"], "2026/04-april.journal");

    let out = glean().args(["--dir", dir.to_str().unwrap(), "refile", "--apply"]).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert!(stdout_of(&out).contains("Moved 1 transaction(s)"));
    assert!(String::from_utf8_lossy(&out.stderr).contains("glean undo"));
    assert!(std::fs::read_to_string(dir.join("2026/04-april.journal")).unwrap().contains("APRIL ROW"));
    assert!(!std::fs::read_to_string(&march).unwrap().contains("APRIL ROW"));

    let out = glean().args(["--dir", dir.to_str().unwrap(), "refile"]).output().unwrap();
    assert!(stdout_of(&out).contains("Nothing to move"), "{}", stdout_of(&out));

    let out = glean().args(["--dir", dir.to_str().unwrap(), "undo"]).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert_eq!(std::fs::read_to_string(&march).unwrap(), misfiled);
    assert!(!dir.join("2026/04-april.journal").exists());
}

// ── undo --batch prefixes and --json errors (leftovers item 3) ─────────────

#[test]
fn undo_batch_takes_a_unique_prefix_like_git() {
    let tmp = tempfile::tempdir().unwrap();
    let (dir, id) = imported(tmp.path());
    let out = glean().args(["undo", "--batch", &id[..8], "--dir", dir.to_str().unwrap()]).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert!(!journals_text(&dir).contains("PAYROLL"));
}

#[test]
fn an_ambiguous_batch_prefix_lists_the_matches_and_changes_nothing() {
    let tmp = tempfile::tempdir().unwrap();
    let (dir, id) = imported(tmp.path());
    // A second batch in the journals whose id shares the first 8 characters.
    let twin_id = format!("{}{}", &id[..8], "-0000-4000-a000-000000000000");
    let twin_journal = dir.join("2026/05-may.journal");
    std::fs::create_dir_all(twin_journal.parent().unwrap()).unwrap();
    std::fs::write(
        &twin_journal,
        format!(
            "2026-05-01 ! Twin Batch\n\
             \x20   ; glean-id: 99999999-9999-4999-8999-999999999999\n\
             \x20   ; glean-import-batch: {twin_id}\n\
             \x20   expenses:food:groceries   $10.00\n\
             \x20   assets:checking:chase    -$10.00\n"
        ),
    )
    .unwrap();
    let before = owned(&dir);

    let out = glean().args(["undo", "--batch", &id[..8], "--dir", dir.to_str().unwrap()]).output().unwrap();
    assert_eq!(out.status.code(), Some(1));
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("matches 2 imports"), "{err}");
    assert!(err.contains(&id) && err.contains(&twin_id), "lists both: {err}");
    assert_eq!(owned(&dir), before, "nothing changed");

    let out = glean().args(["undo", "--batch", "ab", "--dir", dir.to_str().unwrap()]).output().unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&out.stderr).contains("at least 4"), "{}", String::from_utf8_lossy(&out.stderr));
}

#[test]
fn undo_and_redo_json_errors_are_json_on_stderr() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = data_dir(tmp.path(), "h", &salary_journal("01", "100.00"));
    let d = dir.to_str().unwrap();
    for args in [vec!["undo", "--json"], vec!["redo", "--json"], vec!["undo", "--json", "--batch", "deadbeef"]] {
        let out = glean().args(&args).args(["--dir", d]).output().unwrap();
        assert_eq!(out.status.code(), Some(1), "{args:?}");
        assert!(out.stdout.is_empty(), "{args:?}: nothing on stdout");
        let v: serde_json::Value = serde_json::from_slice(&out.stderr)
            .unwrap_or_else(|e| panic!("{args:?}: stderr is not JSON ({e}): {}", String::from_utf8_lossy(&out.stderr)));
        assert!(v["error"].as_str().is_some_and(|m| !m.is_empty()), "{args:?}: {v}");
    }
}
