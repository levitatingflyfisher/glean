//! A folder (or several files) imported as one batch. Regressions for the two
//! bugs the Go differential port found in `glean import <FOLDER>` (glean-go
//! `docs/plans/reports/oct-2026c-mirror.md`, "Rust bugs found"): the same
//! statement twice booked twice, and the same paystub twice booked two
//! paychecks while the summary said one.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const TOML: &str = "[sync]\njournal_dir = \".\"\ncache_path = \":memory:\"\n\n\
                    [import.accounts]\n\"chase-checking\" = \"assets:checking:main\"\n\n\
                    [paystub]\nperson = \"sam\"\ndeposit_account = \"assets:checking:main\"\n";

const STATEMENT: &str = "\
Details,Posting Date,Description,Amount,Type,Balance,Check or Slip #
CREDIT,03/01/2026,PAYROLL DIRECT DEPOSIT,5000.00,ACH_CREDIT,5000.00,
DEBIT,03/05/2026,CORNER GROCERY,-125.00,DEBIT_CARD,4875.00,
DEBIT,03/15/2026,AMAZON PRIME,-50.00,ACH_DEBIT,4825.00,
";

/// The stub fixture's net (the fixture text is fixed, so the amount is not round).
const STUB_NET: &str = "2056.01"; // made-up amount

/// The stub's net, deposited by the bank three days later.
fn bank_csv() -> String {
    format!(
        "Details,Posting Date,Description,Amount,Type,Balance,Check or Slip #\n\
         CREDIT,03/02/2026,EXAMPLE ROBOTICS PAYROLL,{STUB_NET},ACH_CREDIT,{STUB_NET},\n"
    )
}

fn stub_text() -> String {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../glean-core/tests/sample/import/paystub_rippling_v1_2026.txt");
    std::fs::read_to_string(p).unwrap()
}

/// `<tmp>/data` (the ledger) with an empty journal and `glean.toml`.
fn ledger(tmp: &Path) -> PathBuf {
    let d = tmp.join("data");
    std::fs::create_dir_all(&d).unwrap();
    std::fs::write(d.join("glean.toml"), TOML).unwrap();
    d
}

fn folder(tmp: &Path, name: &str, files: &[(&str, &str)]) -> PathBuf {
    let f = tmp.join(name);
    std::fs::create_dir_all(&f).unwrap();
    for (n, body) in files {
        std::fs::write(f.join(n), body).unwrap();
    }
    f
}

/// A `pdftotext` that prints the file it is handed, so a stub's text fixture
/// imports as a PDF through the real code path.
fn shim(tmp: &Path) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let bin = tmp.join("shim");
    std::fs::create_dir_all(&bin).unwrap();
    let exe = bin.join("pdftotext");
    std::fs::write(&exe, "#!/bin/sh\nexec cat \"$3\"\n").unwrap();
    std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o755)).unwrap();
    bin
}

fn glean(dir: &Path, args: &[&Path], path_prefix: Option<&Path>) -> Output {
    let mut c = Command::new(env!("CARGO_BIN_EXE_glean"));
    c.arg("--dir").arg(dir).arg("import").args(args).arg("--yes");
    if let Some(p) = path_prefix {
        let old = std::env::var("PATH").unwrap_or_default();
        c.env("PATH", format!("{}:{old}", p.display()));
    }
    c.output().unwrap()
}

fn out(o: &Output) -> String { String::from_utf8_lossy(&o.stdout).into_owned() }
fn err(o: &Output) -> String { String::from_utf8_lossy(&o.stderr).into_owned() }

/// Transactions written to the journals, counted from the files.
fn written(dir: &Path, needle: &str) -> usize {
    walkdir(dir).iter()
        .filter(|p| p.extension().is_some_and(|x| x == "journal"))
        .map(|p| std::fs::read_to_string(p).unwrap().matches(needle).count())
        .sum()
}

fn walkdir(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for e in std::fs::read_dir(dir).unwrap().flatten() {
        let p = e.path();
        if p.is_dir() { out.extend(walkdir(&p)); } else { out.push(p); }
    }
    out
}

/// The `New` and `Dup` cells of one file's row in the batch table.
fn row(stdout: &str, file: &str) -> (String, String) {
    let line = stdout.lines().find(|l| l.starts_with(file))
        .unwrap_or_else(|| panic!("no row for {file}:\n{stdout}"));
    let cells: Vec<&str> = line[file.len()..].split_whitespace().collect();
    (cells[0].to_string(), cells[1].to_string())
}

#[test]
fn two_copies_of_one_statement_in_a_folder_import_once() {
    let tmp = tempfile::tempdir().unwrap();
    let d = ledger(tmp.path());
    let twice = folder(tmp.path(), "twice", &[("a.csv", STATEMENT), ("b.csv", STATEMENT)]);

    let o = glean(&d, &[&twice], None);
    let s = out(&o);
    assert!(o.status.success(), "{s}\n{}", err(&o));
    assert_eq!(row(&s, "a.csv"), ("3".into(), "0".into()), "{s}");
    assert_eq!(row(&s, "b.csv"), ("0".into(), "3".into()), "the copy's rows are duplicates:\n{s}");
    assert!(s.contains("Imported 3 transaction(s) from 1 file(s)"), "{s}");
    assert_eq!(written(&d, "; glean-id:"), 3);

    // And the ledger agrees: either file again finds nothing new.
    let again = glean(&d, &[&twice.join("b.csv")], None);
    assert!(out(&again).contains("New:         0") || out(&again).contains("Nothing new"), "{}", out(&again));
}

#[test]
fn the_same_paystub_twice_in_a_folder_books_one_paycheck() {
    let tmp = tempfile::tempdir().unwrap();
    let d = ledger(tmp.path());
    let bin = shim(tmp.path());
    let bank = folder(tmp.path(), "bank", &[("bank.csv", &bank_csv())]);
    assert!(glean(&d, &[&bank.join("bank.csv")], None).status.success());

    let text = stub_text();
    let stubs = folder(tmp.path(), "stubs", &[("a.pdf", &text), ("b.pdf", &text)]);
    let o = glean(&d, &[&stubs], Some(&bin));
    let s = out(&o);
    assert!(o.status.success(), "exit {:?}\n{s}\n{}", o.status.code(), err(&o));
    assert_eq!(row(&s, "a.pdf"), ("1".into(), "0".into()), "{s}");
    assert_eq!(row(&s, "b.pdf"), ("0".into(), "1".into()), "{s}");
    assert!(s.lines().any(|l| l.starts_with("b.pdf") && l.contains("paystub already imported")), "{s}");
    assert!(s.contains("Imported 1 transaction(s) from 1 file(s); voided 1 bank deposit(s)."), "{s}");
    assert_eq!(written(&d, "Paycheck — "), 1, "one paycheck, income counted once");
}

#[test]
fn a_file_that_fails_after_writing_is_still_in_the_count() {
    let tmp = tempfile::tempdir().unwrap();
    let d = ledger(tmp.path());
    let inbox = folder(tmp.path(), "inbox", &[("a.csv", STATEMENT)]);
    // The default statements folder is `<data>/../statements`: make it a
    // file, so the copy that follows the journal write fails.
    std::fs::write(tmp.path().join("statements"), "not a directory").unwrap();

    let o = glean(&d, &[&inbox], None);
    let s = out(&o);
    assert!(!o.status.success(), "a failed file fails the run:\n{s}");
    assert!(err(&o).contains("a.csv"), "the failure names the file: {}", err(&o));
    assert_eq!(written(&d, "; glean-id:"), 3);
    assert!(s.contains("Imported 3 transaction(s) from 1 file(s)"),
        "the summary counts what was written:\n{s}");
}

#[test]
fn a_stub_and_a_re_download_of_its_deposit_in_one_folder_book_the_pay_once() {
    // The deposit is already in the ledger. The folder holds the stub (which
    // voids it) and the bank statement again; the stub reads first. The
    // re-downloaded deposit is a duplicate of the ledger's — it must not come
    // back as new just because the stub will void it.
    let tmp = tempfile::tempdir().unwrap();
    let d = ledger(tmp.path());
    let bin = shim(tmp.path());
    let bank = folder(tmp.path(), "bank", &[("bank.csv", &bank_csv())]);
    assert!(glean(&d, &[&bank.join("bank.csv")], None).status.success());

    let text = stub_text();
    let inbox = folder(tmp.path(), "inbox", &[("a-stub.pdf", &text), ("b-bank.csv", &bank_csv())]);
    let o = glean(&d, &[&inbox], Some(&bin));
    let s = out(&o);
    assert!(o.status.success(), "exit {:?}\n{s}\n{}", o.status.code(), err(&o));
    assert_eq!(row(&s, "b-bank.csv"), ("0".into(), "1".into()), "{s}");
    assert!(s.contains("voided 1 bank deposit(s)"), "{s}");
    assert_eq!(written(&d, "Paycheck — "), 1);
    assert_eq!(written(&d, "EXAMPLE ROBOTICS PAYROLL"), 1, "only the voided original, no live copy");
    let live: usize = walkdir(&d).iter()
        .filter(|p| p.extension().is_some_and(|x| x == "journal"))
        .map(|p| std::fs::read_to_string(p).unwrap().lines()
            .filter(|l| l.starts_with("2026-03-02") && l.contains("EXAMPLE ROBOTICS PAYROLL")).count())
        .sum();
    assert_eq!(live, 0, "the deposit is not booked live again");
}

#[test]
fn two_stubs_in_one_folder_never_claim_one_deposit() {
    // Two different stubs (a day apart) fit the one deposit. The first claims
    // it; the second is told plainly there is none left, rather than being
    // promised a void that would fail after its split is written.
    let tmp = tempfile::tempdir().unwrap();
    let d = ledger(tmp.path());
    let bin = shim(tmp.path());
    let bank = folder(tmp.path(), "bank", &[("bank.csv", &bank_csv())]);
    assert!(glean(&d, &[&bank.join("bank.csv")], None).status.success());

    let text = stub_text();
    let later = text.replacen("02/27/2026", "02/28/2026", 1);
    let stubs = folder(tmp.path(), "stubs", &[("a.pdf", &text), ("b.pdf", &later)]);
    let o = glean(&d, &[&stubs], Some(&bin));
    let s = out(&o);
    assert!(o.status.success(), "exit {:?}\n{s}\n{}", o.status.code(), err(&o));
    assert!(s.lines().any(|l| l.starts_with("b.pdf") && l.contains("no deposit of 2056.01")), "{s}");  // made-up amount
    assert!(s.contains("Imported 2 transaction(s) from 2 file(s); voided 1 bank deposit(s)."), "{s}");
}
