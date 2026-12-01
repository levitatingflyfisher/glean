//! Notes in the one free-text search, and `glean balance` / `glean reconcile`.
//!
//! Driven against the built binary over a small private ledger: a checking
//! account, a card, a pending row with a note, a reviewed row, and a row a few
//! days after the statement date.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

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

const NOTED: &str = "10000000-0000-4000-8000-000000000001";
const GROCERY: &str = "10000000-0000-4000-8000-000000000002";

const MARCH: &str = "2026-03-01 * Opening balance
    ; glean-id: 10000000-0000-4000-8000-000000000000
    assets:checking:sample-bank               $1000.00
    equity:opening                     -$1000.00

2026-03-05 ! AMZN MKTP US*2K4
    ; glean-id: 10000000-0000-4000-8000-000000000001
    ; glean-notes: Birthday gift for ZÜRICH cousins
    expenses:uncategorized                $45.00
    liabilities:credit:sample-card              -$45.00

2026-03-10 ! Corner Grocery
    ; glean-id: 10000000-0000-4000-8000-000000000002
    expenses:uncategorized               $125.00
    assets:checking:sample-bank               -$125.00

2026-03-12 * Paycheck
    ; glean-id: 10000000-0000-4000-8000-000000000003
    assets:checking:sample-bank               $2000.00
    income:salary                      -$2000.00

2026-04-02 ! Shell Oil
    ; glean-id: 10000000-0000-4000-8000-000000000004
    expenses:uncategorized                $40.00
    assets:checking:sample-bank                -$40.00
";

fn data(tmp: &Path) -> PathBuf {
    let dir = tmp.join("h");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("glean.toml"), TOML).unwrap();
    std::fs::write(dir.join("march.journal"), MARCH).unwrap();
    dir
}

fn run(dir: &Path, args: &[&str]) -> Output {
    glean().arg("--dir").arg(dir).args(args).output().unwrap()
}

fn stdout(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).into_owned()
}

fn stderr(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}

fn ids_of(json: &str) -> Vec<String> {
    let v: serde_json::Value = serde_json::from_str(json).unwrap();
    v.as_array().unwrap().iter().map(|t| t["id"].as_str().unwrap().to_string()).collect()
}

fn tmpdir() -> tempfile::TempDir {
    tempfile::tempdir().unwrap()
}

// ── 1. notes are searchable ────────────────────────────────────────────────

#[test]
fn search_finds_a_row_by_its_note_case_insensitively() {
    let tmp = tmpdir();
    let dir = data(tmp.path());
    let o = run(&dir, &["search", "zürich", "--json"]);
    assert!(o.status.success(), "{}", stderr(&o));
    assert_eq!(ids_of(&stdout(&o)), vec![NOTED.to_string()]);

    let o = run(&dir, &["search", "BIRTHDAY"]);
    assert!(o.status.success(), "{}", stderr(&o));
    assert!(stdout(&o).contains("AMZN"), "{}", stdout(&o));
}

#[test]
fn categorize_picks_pending_rows_by_their_note() {
    let tmp = tmpdir();
    let dir = data(tmp.path());
    let o = run(&dir, &["categorize", "birthday gift", "expenses:gifts"]);
    assert!(o.status.success(), "{}", stderr(&o));
    assert!(stdout(&o).contains("Categorized 1 transaction(s)"), "{}", stdout(&o));
    let j = std::fs::read_to_string(dir.join("march.journal")).unwrap();
    assert!(j.contains("expenses:gifts"), "{j}");
    // The grocery row, which has no such note, is untouched.
    let o = run(&dir, &["search", "corner grocery", "--json"]);
    let v: serde_json::Value = serde_json::from_str(&stdout(&o)).unwrap();
    assert_eq!(v[0]["id"], GROCERY);
    assert_eq!(v[0]["reviewed"], false);
}

#[test]
fn search_help_names_the_note() {
    let o = glean().args(["search", "--help"]).output().unwrap();
    assert!(stdout(&o).contains("note"), "{}", stdout(&o));
}

// ── 2. glean balance ───────────────────────────────────────────────────────

#[test]
fn balance_lists_assets_and_liabilities_from_your_side_then_net_worth() {
    let tmp = tmpdir();
    let dir = data(tmp.path());
    let o = run(&dir, &["balance", "--as-of", "2026-03-31"]);
    assert!(o.status.success(), "{}", stderr(&o));
    let out = stdout(&o);
    assert!(out.starts_with("Balances as of 2026-03-31\n"), "{out}");
    let line = |acct: &str| out.lines().find(|l| l.trim_start().starts_with(acct)).unwrap_or("").split_whitespace().collect::<Vec<_>>().join(" ");
    assert_eq!(line("assets:checking:sample-bank"), "assets:checking:sample-bank have 2875.00");  // made-up amount
    assert_eq!(line("liabilities:credit:sample-card"), "liabilities:credit:sample-card owe 45.00", "a card's debt reads positive");
    assert_eq!(line("Net worth"), "Net worth 2830.00");  // made-up amount
    assert!(!out.contains("expenses:"), "{out}");
}

#[test]
fn balance_of_a_named_tree_and_json_carry_the_raw_sign() {
    let tmp = tmpdir();
    let dir = data(tmp.path());
    let o = run(&dir, &["balance", "liabilities", "assets:checking", "--as-of", "2026-04-30", "--json"]);
    assert!(o.status.success(), "{}", stderr(&o));
    let v: serde_json::Value = serde_json::from_str(&stdout(&o)).unwrap();
    assert_eq!(v["as_of"], "2026-04-30");
    assert_eq!(v["accounts"][0], serde_json::json!({"account": "liabilities", "label": "owe", "amount": "45.00", "raw": "-45.00"}));
    assert_eq!(v["accounts"][1], serde_json::json!({"account": "assets:checking", "label": "have", "amount": "2835.00", "raw": "2835.00"}));  // made-up amount
    assert!(v.get("net_worth").is_none(), "net worth only when listing every account");
}

#[test]
fn balance_of_an_unknown_account_fails_and_names_the_listing() {
    let tmp = tmpdir();
    let dir = data(tmp.path());
    let o = run(&dir, &["balance", "assets:chekcing"]);
    assert_eq!(o.status.code(), Some(1));
    assert!(stderr(&o).contains("No account named assets:chekcing"), "{}", stderr(&o));
}

// ── 2. glean reconcile ─────────────────────────────────────────────────────

#[test]
fn reconcile_that_agrees_writes_the_desktops_marker_and_undo_takes_it_back() {
    let tmp = tmpdir();
    let dir = data(tmp.path());
    let before = std::fs::read_to_string(dir.join("march.journal")).unwrap();
    let o = run(&dir, &["reconcile", "assets:checking:sample-bank", "--balance", "2875.00", "--as-of", "2026-03-31"]);  // made-up amount
    assert!(o.status.success(), "{}", stderr(&o));
    let out = stdout(&o);
    assert!(out.contains("assets:checking:sample-bank agrees with the statement: have 2875.00 on 2026-03-31."), "{out}");  // made-up amount
    assert!(out.contains("Undo: glean undo"), "{out}");
    let marker = std::fs::read_to_string(dir.join("2026/03-march.journal")).unwrap();
    assert!(marker.contains("2026-03-31 * Reconciliation"), "{marker}");
    assert!(marker.contains("; reconciled-balance:2875.00"), "{marker}");  // made-up amount

    let o = run(&dir, &["undo"]);
    assert!(o.status.success(), "{}", stderr(&o));
    assert!(!dir.join("2026/03-march.journal").exists());
    assert_eq!(std::fs::read_to_string(dir.join("march.journal")).unwrap(), before);
}

#[test]
fn reconcile_a_card_takes_what_you_owe_and_writes_the_raw_sign() {
    let tmp = tmpdir();
    let dir = data(tmp.path());
    let o = run(&dir, &["reconcile", "liabilities:credit:sample-card", "--balance", "45", "--as-of", "2026-03-31"]);
    assert!(o.status.success(), "{}{}", stdout(&o), stderr(&o));
    assert!(stdout(&o).contains("owe 45.00"), "{}", stdout(&o));
    let marker = std::fs::read_to_string(dir.join("2026/03-march.journal")).unwrap();
    assert!(marker.contains("; reconciled-balance:-45\n"), "the marker is the desktop's, raw sign:\n{marker}");
}

#[test]
fn reconcile_dry_run_checks_and_writes_nothing() {
    let tmp = tmpdir();
    let dir = data(tmp.path());
    let o = run(&dir, &["reconcile", "assets:checking:sample-bank", "--balance", "2875.00", "--as-of", "2026-03-31", "--dry-run"]);  // made-up amount
    assert!(o.status.success());
    assert!(stdout(&o).contains("Nothing was written (--dry-run)."), "{}", stdout(&o));
    assert!(!dir.join("2026").exists());
}

#[test]
fn reconcile_that_disagrees_exits_1_names_the_culprits_and_writes_nothing() {
    let tmp = tmpdir();
    let dir = data(tmp.path());
    // The bank's statement already carries the 04-02 Shell charge.
    let o = run(&dir, &["reconcile", "assets:checking:sample-bank", "--balance", "2835.00", "--as-of", "2026-03-31"]);  // made-up amount
    assert_eq!(o.status.code(), Some(1), "{}", stderr(&o));
    let out = stdout(&o);
    assert!(out.contains("does not agree with the statement on 2026-03-31"), "{out}");
    assert!(out.contains("40.00  (ledger − statement)"), "{out}");
    let pending = out.lines().find(|l| l.contains("Corner Grocery")).unwrap();
    assert!(pending.contains("-125.00") && pending.contains(GROCERY), "{pending}");  // made-up amount
    let shell = out.lines().find(|l| l.contains("Shell Oil")).unwrap();
    assert!(shell.contains("← exactly the difference"), "{shell}");
    assert!(out.contains("Never reconciled before."), "{out}");
    assert!(out.ends_with("Nothing was written.\n"), "{out}");
    assert!(!dir.join("2026").exists());
}

#[test]
fn reconcile_json_reports_both_sides_and_whether_it_wrote() {
    let tmp = tmpdir();
    let dir = data(tmp.path());
    let o = run(&dir, &["reconcile", "liabilities:credit:sample-card", "--balance", "0", "--as-of", "2026-03-31", "--json"]);
    assert_eq!(o.status.code(), Some(1));
    let v: serde_json::Value = serde_json::from_str(&stdout(&o)).unwrap();
    assert_eq!(v["matches"], false);
    assert_eq!(v["label"], "owe");
    assert_eq!(v["ledger"], "45.00");
    assert_eq!(v["ledger_raw"], "-45.00");
    assert_eq!(v["difference"], "45.00");
    assert_eq!(v["written"], false);
    assert_eq!(v["pending"][0]["id"], NOTED);
    assert_eq!(v["pending"][0]["amount"], "45.00", "a charge adds to what you owe");
    assert_eq!(v["pending"][0]["explains"], true);
}

#[test]
fn reconcile_refuses_a_category_and_an_unknown_account() {
    let tmp = tmpdir();
    let dir = data(tmp.path());
    let o = run(&dir, &["reconcile", "expenses:uncategorized", "--balance", "1"]);
    assert_eq!(o.status.code(), Some(1));
    assert!(stderr(&o).contains("not an asset or liability account"), "{}", stderr(&o));
    let o = run(&dir, &["reconcile", "assets:savings", "--balance", "1"]);
    assert_eq!(o.status.code(), Some(1));
    assert!(stderr(&o).contains("No account named assets:savings"), "{}", stderr(&o));
}

#[test]
fn reconcile_takes_a_negative_balance_without_an_equals_sign() {
    let tmp = tmpdir();
    let dir = data(tmp.path());
    let o = run(&dir, &["reconcile", "liabilities:credit:sample-card", "--balance", "-45", "--as-of", "2026-03-31", "--dry-run"]);
    assert_eq!(o.status.code(), Some(1), "parsed, and disagrees: {}", stderr(&o));
}
