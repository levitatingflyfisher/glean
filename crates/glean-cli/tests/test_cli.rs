use std::{fs, io::Write, process::Stdio};
use std::process::Command;
use tempfile::tempdir;

fn glean_bin() -> std::path::PathBuf {
    let mut path = std::env::current_exe().unwrap();
    path.pop(); // remove test binary name
    path.pop(); // remove 'deps'
    path.push("glean");
    path
}

#[test]
fn status_outputs_five_numbers() {
    let output = Command::new(glean_bin())
        .args(["status", "--dir", "tests/sample", "--month", "2026-03"])
        .output()
        .expect("failed to run glean");

    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(output.status.success(), "glean status failed:\n{}", String::from_utf8_lossy(&output.stderr));
    assert!(stdout.contains("4000.00"), "expected income in output:\n{stdout}");
    assert!(stdout.contains("550.00"),  "expected expenses in output:\n{stdout}");
    assert!(stdout.contains("3450.00"), "expected net cash flow in output:\n{stdout}");
}

#[test]
fn status_outputs_tithing() {
    let output = Command::new(glean_bin())
        .args(["status", "--dir", "tests/sample", "--month", "2026-03"])
        .output()
        .expect("failed to run glean");

    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(output.status.success());
    assert!(stdout.contains("400.00"), "expected tithing in output:\n{stdout}");
}

fn minimal_review_toml() -> &'static str {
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

const PENDING_TX: &str = "2026-03-05 ! Test Merchant
    ; glean-id: 22222222-2222-4222-b222-222222222222
    expenses:uncategorized               $40.00
    liabilities:credit:test             -$40.00
";

/// Report `t·F8`, companion to `review_refuses_piped_stdin`: the refusal does
/// not depend on what is in the journal. A script that runs `glean review`
/// gets the same exit code and the same redirect whether or not anything is
/// pending — a data-dependent exit code would be worse than either answer.
#[test]
fn review_refuses_piped_stdin_even_with_nothing_pending() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), minimal_review_toml()).unwrap();

    // `Command::output()` gives the child a null stdin — not a terminal.
    let output = std::process::Command::new(glean_bin())
        .args(["review", "--dir", dir.path().to_str().unwrap()])
        .output()
        .expect("failed to run glean review");

    assert_eq!(output.status.code(), Some(2), "a refusal to prompt exits 2, like every prompt");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("refusing to prompt: stdin is not a terminal — glean review is interactive"),
        "stderr must redirect the caller:\n{stderr}",
    );
}

#[test]
fn status_json_has_all_fields() {
    let output = Command::new(glean_bin())
        .args(["status", "--dir", "tests/sample", "--month", "2026-03", "--json"])
        .output()
        .expect("failed to run glean");
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let stdout = String::from_utf8_lossy(&output.stdout);
    let v: serde_json::Value = serde_json::from_str(&stdout)
        .expect("expected valid JSON");
    assert_eq!(v["year"],       2026);
    assert_eq!(v["month"],      3);
    assert_eq!(v["income"],     "4000.00");
    assert_eq!(v["expenses"],   "550.00");
    assert!(v["savings_rate_pct"].is_string());
    assert!(v["net_worth"].is_string());
    assert!(v["tithing"]["rate_pct"].is_string());
    assert!(v["tithing"]["balance"].is_string());
}

#[test]
fn tithing_human_readable() {
    let output = Command::new(glean_bin())
        .args(["tithing", "--dir", "tests/sample", "--year", "2026"])
        .output()
        .expect("failed to run glean");
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("400.00"), "expected tithing amounts:\n{stdout}");
    assert!(stdout.contains("10"),     "expected rate in output:\n{stdout}");
}

#[test]
fn tithing_json_has_all_fields() {
    let output = Command::new(glean_bin())
        .args(["tithing", "--dir", "tests/sample", "--year", "2026", "--json"])
        .output()
        .expect("failed to run glean");
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let stdout = String::from_utf8_lossy(&output.stdout);
    let v: serde_json::Value = serde_json::from_str(&stdout)
        .expect("expected valid JSON");
    assert_eq!(v["year"],     2026);
    assert_eq!(v["base"],     "4000.00");
    assert_eq!(v["owed"],     "400.00");
    assert_eq!(v["paid"],     "400.00");
    assert_eq!(v["balance"],  "0.00");
    assert!(v["rate_pct"].is_string());
}

#[test]
fn tithing_with_no_base_income_says_so() {
    // The fixture has no income in 2025: base is 0, owed is 0. That must read
    // as "no income recorded", never as a paid balance.
    let output = Command::new(glean_bin())
        .args(["tithing", "--dir", "tests/sample", "--year", "2025"])
        .output()
        .expect("failed to run glean");
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("No income recorded"), "expected no-income state:\n{stdout}");
    assert!(!stdout.contains("Balance"), "no balance verdict without a base:\n{stdout}");

    let output = Command::new(glean_bin())
        .args(["tithing", "--dir", "tests/sample", "--year", "2025", "--json"])
        .output()
        .expect("failed to run glean");
    let v: serde_json::Value = serde_json::from_slice(&output.stdout).expect("valid JSON");
    assert_eq!(v["no_base_income"], true);

    let output = Command::new(glean_bin())
        .args(["tithing", "--dir", "tests/sample", "--year", "2026", "--json"])
        .output()
        .expect("failed to run glean");
    let v: serde_json::Value = serde_json::from_slice(&output.stdout).expect("valid JSON");
    assert_eq!(v["no_base_income"], false);
}

/// A data dir whose March paycheck lands in `income_account`, with the
/// given tithing rate and a $50 payment to expenses:giving:tithing.
fn tithing_dir(rate: &str, income_account: &str) -> tempfile::TempDir {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), format!(
        "[tithing]\nbase_accounts = [\"income:salary\"]\nexclude_accounts = []\nrate = {rate}\n"
    )).unwrap();
    fs::write(dir.path().join("2026.journal"), format!("
2026-03-01 * PAYROLL DIRECT DEPOSIT
    ; glean-id: cccccccc-cccc-4ccc-cccc-cccccccccccc
    assets:checking:sample-bank      $5000.00
    {income_account}      -$5000.00

2026-03-15 * Church
    ; glean-id: dddddddd-dddd-4ddd-dddd-dddddddddddd
    expenses:giving:tithing     $50.00
    assets:checking:sample-bank      -$50.00
")).unwrap();
    dir
}

fn run_in(dir: &std::path::Path, args: &[&str]) -> (String, String, Option<i32>) {
    let o = Command::new(glean_bin()).arg("--dir").arg(dir).args(args).output().unwrap();
    (String::from_utf8_lossy(&o.stdout).into_owned(),
     String::from_utf8_lossy(&o.stderr).into_owned(),
     o.status.code())
}

#[test]
fn tithing_paid_row_names_the_accounts_it_sums() {
    let output = Command::new(glean_bin())
        .args(["tithing", "--dir", "tests/sample", "--year", "2026"])
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    let paid = stdout.lines().find(|l| l.starts_with("Paid")).expect(&stdout);
    assert!(paid.contains("(expenses:giving:tithing)"), "Paid names its source:\n{stdout}");

    let output = Command::new(glean_bin())
        .args(["tithing", "--dir", "tests/sample", "--year", "2026", "--json"])
        .output()
        .unwrap();
    let v: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(v["paid_accounts"], serde_json::json!(["expenses:giving:tithing"]));
    assert_eq!(v["off"], false);
}

#[test]
fn tithing_rate_zero_says_off_on_every_cli_surface() {
    let dir = tithing_dir("0.0", "income:salary");
    for args in [
        vec!["tithing", "--year", "2026"],
        vec!["status", "--month", "2026-03"],
        vec!["status", "--year", "2026"],
    ] {
        let (out, err, code) = run_in(dir.path(), &args);
        assert_eq!(code, Some(0), "{args:?}: {err}");
        assert!(out.contains("Tithing off"), "{args:?} states it:\n{out}");
        assert!(!out.contains("Balance"), "{args:?} draws no verdict:\n{out}");
        assert!(!out.contains("Owed"), "{args:?} owes nothing to show:\n{out}");
    }
    let (out, _, _) = run_in(dir.path(), &["tithing", "--year", "2026", "--json"]);
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["off"], true);
}

/// A base driven to zero or below by exclude_accounts is not "no income":
/// income:salary carried real money and the taxes subtracted more. The
/// message must say that, not "No income of any kind is recorded".
#[test]
fn tithing_base_excluded_below_zero_says_so_not_no_income() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"),
        "[tithing]\nbase_accounts = [\"income:salary\"]\nexclude_accounts = [\"expenses:taxes\"]\nrate = 0.10\n").unwrap();
    fs::write(dir.path().join("2026.journal"), "
2026-01-05 * Paycheck
    ; glean-id: cccccccc-cccc-4ccc-cccc-cccccccccccc
    assets:checking:sample-bank      $2000.00
    income:salary             -$2000.00

2026-01-15 * Estimated tax
    ; glean-id: dddddddd-dddd-4ddd-dddd-dddddddddddd
    expenses:taxes             $3000.00
    assets:checking:sample-bank     -$3000.00
").unwrap();
    let (out, err, code) = run_in(dir.path(), &["tithing", "--year", "2026"]);
    assert_eq!(code, Some(0), "{err}");
    assert!(!out.contains("No income of any kind"), "salary is income:\n{out}");
    assert!(out.contains("income:salary carried 2000.00"), "{out}");
    assert!(out.contains("exclude_accounts subtract 3000.00"), "{out}");
    assert!(!out.contains(" has "), "the income is in the base, not elsewhere:\n{out}");
    assert!(!out.contains("Balance"), "{out}");
    let (out, _, _) = run_in(dir.path(), &["tithing", "--year", "2026", "--json"]);
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["gross_base"], "2000.00");
    assert_eq!(v["excluded"], "3000.00");
}

#[test]
fn tithing_no_income_names_where_the_income_landed() {
    let dir = tithing_dir("0.10", "income:uncategorized");
    for args in [
        vec!["tithing", "--year", "2026"],
        vec!["status", "--month", "2026-03"],
        vec!["status", "--year", "2026"],
    ] {
        let (out, err, code) = run_in(dir.path(), &args);
        assert_eq!(code, Some(0), "{args:?}: {err}");
        assert!(out.contains("No income recorded yet in income:salary"), "{args:?}:\n{out}");
        assert!(out.contains("income:uncategorized has 5000.00"), "{args:?} names where it is:\n{out}");
        assert!(out.contains("glean rule add"), "{args:?} suggests a rule:\n{out}");
        assert!(!out.contains("Balance"), "{args:?}:\n{out}");
    }
    let (out, _, _) = run_in(dir.path(), &["status", "--year", "2026", "--json"]);
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["tithing"]["no_base_income"], true, "status --year JSON carries the state too");
    assert_eq!(v["tithing"]["income_elsewhere"][0]["account"], "income:uncategorized");
}

#[test]
fn add_writes_transaction_to_journal() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), minimal_review_toml()).unwrap();

    let output = Command::new(glean_bin())
        .args([
            "add",
            "--dir",    dir.path().to_str().unwrap(),
            "--date",   "2026-03-15",
            "--payee",  "Farmers Market",
            "--amount", "15.50",
            "--from",   "assets:cash",
            "--category", "expenses:food:groceries",
        ])
        .output()
        .expect("failed to run glean add");

    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));

    // Journal file should exist at YYYY/MM-month.journal path
    let journal = dir.path().join("2026").join("03-march.journal");
    assert!(journal.exists(), "journal file not created");
    let content = fs::read_to_string(&journal).unwrap();
    assert!(content.contains("Farmers Market"), "payee not in journal");
    assert!(content.contains("expenses:food:groceries"), "category not in journal");
    assert!(content.contains("15.50"), "amount not in journal");
    assert!(content.contains("assets:cash"), "from account not in journal");
}

#[test]
fn export_csv_has_header_and_transactions() {
    let output = Command::new(glean_bin())
        .args(["export", "--dir", "tests/sample", "--year", "2026", "--format", "csv"])
        .output()
        .expect("failed to run glean export");
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let stdout = String::from_utf8_lossy(&output.stdout);
    // Report `A:A-EXPORT-1`: the CLI prints `glean_core::export::transactions_to_csv`
    // now — the same header the GUI writes, `Tags` and `ID` included, and
    // `Reviewed` kept (last, so nothing else shifts). This assertion pinned the
    // old private writer's row.
    assert!(
        stdout.starts_with("Date,Payee,Amount,Account,Currency,Tags,ID,Reviewed,Money in/out\n"),
        "missing CSV header; got: {}",
        stdout.lines().next().unwrap_or(""),
    );
    assert!(stdout.contains("4000"), "expected income transaction");
}

#[test]
fn export_json_is_valid_array() {
    let output = Command::new(glean_bin())
        .args(["export", "--dir", "tests/sample", "--year", "2026", "--format", "json"])
        .output()
        .expect("failed to run glean export");
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let stdout = String::from_utf8_lossy(&output.stdout);
    let v: serde_json::Value = serde_json::from_str(&stdout).expect("expected valid JSON");
    assert!(v.is_array(), "expected JSON array");
    assert!(!v.as_array().unwrap().is_empty(), "expected non-empty array");
}

#[test]
fn export_month_filter_returns_subset() {
    let output = Command::new(glean_bin())
        .args(["export", "--dir", "tests/sample",
               "--year", "2026", "--month", "3", "--format", "csv"])
        .output()
        .expect("failed to run glean export");
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let stdout = String::from_utf8_lossy(&output.stdout);
    let lines: Vec<&str> = stdout.lines().collect();
    assert!(lines.len() > 1, "expected data rows besides header");
    for line in lines.iter().skip(1) {
        if !line.is_empty() {
            assert!(line.starts_with("2026-03-"), "unexpected date: {line}");
        }
    }
}

/// `add` writes a pending transaction that reads back. This used to drive the
/// interactive `review` loop over a pipe; report `t·F8` closed that door, so
/// it asks the non-interactive surface — `search` — the same question.
#[test]
fn add_transaction_reads_back_as_pending() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), minimal_review_toml()).unwrap();

    Command::new(glean_bin())
        .args([
            "add",
            "--dir", dir.path().to_str().unwrap(),
            "--date", "2026-03-15",
            "--payee", "Test Store",
            "--amount", "25.00",
            "--from", "assets:cash",
            "--category", "expenses:food:groceries",
        ])
        .output().unwrap();

    let out = Command::new(glean_bin())
        .args(["search", "Test Store", "--dir", dir.path().to_str().unwrap()])
        .output().unwrap();
    assert!(out.status.success(), "stderr: {}", String::from_utf8_lossy(&out.stderr));
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("Test Store"), "added transaction not found:\n{stdout}");
}

// ── link-reimbursement ───────────────────────────────────────────────────────

fn setup_reimbursement_dir(dir: &std::path::Path) {
    fs::write(dir.join("glean.toml"), minimal_review_toml()).unwrap();
    fs::write(
        dir.join("march.journal"),
        "2026-03-14 * Salad Place\n    \
         ; glean-id: aaaaaaaa-aaaa-4aaa-aaaa-aaaaaaaaaaaa\n    \
         expenses:food:restaurants    $60.00\n    \
         liabilities:credit:sample-card     -$60.00\n\n\
         2026-03-17 ! Venmo from @example-friend\n    \
         ; glean-id: bbbbbbbb-bbbb-4bbb-bbbb-bbbbbbbbbbbb\n    \
         assets:venmo                 $30.00\n    \
         expenses:food:restaurants   -$30.00\n",
    )
    .unwrap();
}

#[test]
fn link_reimbursement_succeeds() {
    let dir = tempdir().unwrap();
    setup_reimbursement_dir(dir.path());

    let output = Command::new(glean_bin())
        .args([
            "link-reimbursement",
            "--dir", dir.path().to_str().unwrap(),
            "--child",  "bbbbbbbb-bbbb-4bbb-bbbb-bbbbbbbbbbbb",
            "--parent", "aaaaaaaa-aaaa-4aaa-aaaa-aaaaaaaaaaaa",
        ])
        .output()
        .unwrap();

    assert!(output.status.success(), "link-reimbursement must exit 0");
    let journal = fs::read_to_string(dir.path().join("march.journal")).unwrap();
    assert!(
        journal.contains("glean-reimbursement-of: aaaaaaaa-aaaa-4aaa-aaaa-aaaaaaaaaaaa"),
        "journal must contain reimbursement-of tag after linking"
    );
}

#[test]
fn link_reimbursement_fails_for_unknown_uuid() {
    let dir = tempdir().unwrap();
    setup_reimbursement_dir(dir.path());

    let output = Command::new(glean_bin())
        .args([
            "link-reimbursement",
            "--dir", dir.path().to_str().unwrap(),
            "--child",  "ffffffff-ffff-4fff-bfff-ffffffffffff",
            "--parent", "aaaaaaaa-aaaa-4aaa-aaaa-aaaaaaaaaaaa",
        ])
        .output()
        .unwrap();

    assert!(!output.status.success(), "link-reimbursement must fail for unknown child UUID");
}

// ── amazon import ──────────────────────────────────────────────────────────

const AMAZON_SCRAPED_CSV: &str = "Order Date,Order ID,Title,Category,Quantity,Item Total,Order Status,Shipment Date
2026-05-22,100-0000005-0000005,\"Sample Blocks | Sample Puzzle\",,2,30.00,Shipped,2026-05-22
2026-05-18,100-0000006-0000006,Sample Lotion,,1,15.00,Shipped,2026-05-18
";

#[test]
fn amazon_import_writes_sidecar() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), minimal_review_toml()).unwrap();
    let csv = dir.path().join("amazon.csv");
    fs::write(&csv, AMAZON_SCRAPED_CSV).unwrap();

    let output = Command::new(glean_bin())
        .args([
            "amazon", "import",
            "--dir", dir.path().to_str().unwrap(),
            csv.to_str().unwrap(),
        ])
        .output()
        .expect("failed to run glean amazon import");

    assert!(output.status.success(),
        "amazon import failed:\nstderr: {}", String::from_utf8_lossy(&output.stderr));
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("Imported 2"), "expected order count in output:\n{stdout}");

    let sidecar = dir.path().join(".glean").join("amazon_orders.jsonl");
    assert!(sidecar.exists(), "sidecar not created at {}", sidecar.display());
    assert_eq!(
        fs::read_to_string(&sidecar).unwrap().lines().count(), 2,
        "expected 2 sidecar entries",
    );
}

// ── search (parity with GUI/TUI filtering) ──────────────────────────────────

const SEARCH_JOURNAL: &str = "2026-03-05 ! Grocermart Wholesale
    ; glean-id: 11111111-1111-4111-b111-111111111111
    expenses:food:groceries              $125.50
    liabilities:credit:sample-card            -$125.50

2026-03-06 ! Beanery
    ; glean-id: 22222222-2222-4222-b222-222222222222
    expenses:food:restaurants            $5.00
    liabilities:credit:sample-card            -$5.00
";

#[test]
fn search_finds_by_payee_and_excludes_non_matches() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), minimal_review_toml()).unwrap();
    fs::write(dir.path().join("march.journal"), SEARCH_JOURNAL).unwrap();

    let output = Command::new(glean_bin())
        .args(["search", "grocermart", "--dir", dir.path().to_str().unwrap()])
        .output().expect("run glean search");
    assert!(output.status.success(), "stderr: {}", String::from_utf8_lossy(&output.stderr));
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("Grocermart Wholesale"), "payee match shown:\n{stdout}");
    assert!(!stdout.contains("Beanery"), "non-match excluded:\n{stdout}");
    assert!(stdout.contains("1 transaction"), "count line:\n{stdout}");
}

#[test]
fn search_matches_account_and_amount_too() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), minimal_review_toml()).unwrap();
    fs::write(dir.path().join("march.journal"), SEARCH_JOURNAL).unwrap();
    let d = dir.path().to_str().unwrap();

    let by_account = Command::new(glean_bin()).args(["search", "groceries", "--dir", d]).output().unwrap();
    assert!(String::from_utf8_lossy(&by_account.stdout).contains("Grocermart"), "account match");

    let by_amount = Command::new(glean_bin()).args(["search", "125.50", "--dir", d]).output().unwrap();
    assert!(String::from_utf8_lossy(&by_amount.stdout).contains("Grocermart"), "amount match");
}

const CATEGORIZE_JOURNAL: &str = "2025-01-05 ! Hilltop Grocery #123
    ; glean-id: 33333333-3333-4333-b333-333333333333
    expenses:uncategorized               $50.00
    assets:checking:test                -$50.00

2025-01-08 ! Hilltop Grocery #456
    ; glean-id: 44444444-4444-4444-b444-444444444444
    expenses:uncategorized               $30.00
    assets:checking:test                -$30.00

2025-01-09 * Beanery
    ; glean-id: 55555555-5555-4555-b555-555555555555
    expenses:food:restaurants            $6.00
    assets:checking:test                -$6.00
";

#[test]
fn categorize_recategorizes_matching_pending_and_marks_reviewed() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), minimal_review_toml()).unwrap();
    fs::write(dir.path().join("2025.journal"), CATEGORIZE_JOURNAL).unwrap();
    let d = dir.path().to_str().unwrap();

    let out = Command::new(glean_bin())
        .args(["categorize", "Hilltop Grocery", "expenses:food:groceries", "--dir", d])
        .output().unwrap();
    assert!(out.status.success(), "stderr:\n{}", String::from_utf8_lossy(&out.stderr));

    let content = fs::read_to_string(dir.path().join("2025.journal")).unwrap();
    // Both Hilltop Grocery pending txns are now groceries AND reviewed (*).
    assert!(content.contains("2025-01-05 * Hilltop Grocery"), "ks1 reviewed:\n{content}");
    assert!(content.contains("2025-01-08 * Hilltop Grocery"), "ks2 reviewed:\n{content}");
    assert_eq!(content.matches("expenses:food:groceries").count(), 2, "both recategorized:\n{content}");
    assert!(!content.contains("expenses:uncategorized"), "no uncategorized left:\n{content}");
    // The already-reviewed Beanery is untouched.
    assert!(content.contains("2025-01-09 * Beanery"));
    assert!(content.contains("expenses:food:restaurants"), "beanery category preserved");
}

#[test]
fn categorize_leaves_non_matching_alone() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), minimal_review_toml()).unwrap();
    fs::write(dir.path().join("2025.journal"), CATEGORIZE_JOURNAL).unwrap();
    let d = dir.path().to_str().unwrap();

    let out = Command::new(glean_bin())
        .args(["categorize", "Nonexistent Merchant", "expenses:food:groceries", "--dir", d])
        .output().unwrap();
    assert!(out.status.success());
    assert!(String::from_utf8_lossy(&out.stdout).to_lowercase().contains("no pending"),
        "expected a no-match notice:\n{}", String::from_utf8_lossy(&out.stdout));
}

// ── clig basics: --version (report `t·F17`, August review item F) ────────────

/// Report `t·F17`: `glean --version` and `glean -V` both exited 2 with
/// `unexpected argument`. `--version` is on clig's standard flag table, and
/// this tool writes to a household's financial records — the version that
/// wrote a journal has to be answerable.
#[test]
fn version_flag_prints_name_and_semver() {
    let output = Command::new(glean_bin())
        .arg("--version")
        .output()
        .expect("failed to run glean --version");

    assert!(
        output.status.success(),
        "--version must exit 0; stderr: {}",
        String::from_utf8_lossy(&output.stderr),
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert_eq!(
        stdout.trim(),
        format!("glean {}", env!("CARGO_PKG_VERSION")),
        "expected `glean <Cargo.toml version>` on stdout, got: {stdout:?}",
    );
}

// ── clig bare-run + script tests (report `t·F14`, August review item N) ──────

/// Report `t·F14`: bare `glean` launched ratatui unconditionally. Off a
/// terminal that surfaced `No such device or address (os error 6)`, exit 1;
/// with stdin a terminal and stdout a pipe it was worse — the TUI ran
/// *invisibly*, the user's screen went blank, and 3,398 bytes of
/// alternate-screen escapes and 24-bit colour went down the pipe. A bare run
/// that has nowhere to draw prints help instead.
#[test]
fn bare_run_off_a_tty_prints_help() {
    // `Command::output()` gives the child a null stdin and a piped stdout —
    // exactly the `glean < /dev/null > out` case from the report.
    let output = Command::new(glean_bin())
        .output()
        .expect("failed to run bare glean");

    assert!(
        output.status.success(),
        "bare glean off a terminal must exit 0; stderr: {}",
        String::from_utf8_lossy(&output.stderr),
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("Usage: glean"),
        "expected clap help on stdout, got:\n{stdout}",
    );
    assert!(
        !stdout.contains('\u{1b}'),
        "help into a pipe must carry no ANSI escapes:\n{stdout:?}",
    );

    // Byte-identical to `glean --help`, trailing newline included — a bare run
    // is the same answer, not a near-copy that differs by a blank line.
    let explicit = Command::new(glean_bin())
        .arg("--help")
        .output()
        .expect("failed to run glean --help");
    assert_eq!(
        output.stdout, explicit.stdout,
        "a bare run off a terminal must print exactly what `glean --help` prints",
    );
}

// ── no mutation from a byte on a pipe (report `t·F5`, `t·F8`; item J) ───────

/// Wait for `child` for at most `budget`, killing it on overrun.
///
/// `Child::wait` has no timeout, and the bug under test (`t·F8`) is an
/// *infinite loop*. Without a bound a regression would hang the whole suite
/// instead of failing one test.
fn wait_within(
    child: &mut std::process::Child,
    budget: std::time::Duration,
) -> Option<std::process::ExitStatus> {
    let deadline = std::time::Instant::now() + budget;
    loop {
        if let Some(status) = child.try_wait().expect("try_wait failed") {
            return Some(status);
        }
        if std::time::Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            return None;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

/// Report `t·F8`: `timeout 5 bash -c "yes 'x' | glean review"` exited 124
/// having printed 1,522,089 lines of `Unknown action. Use a, r, s, or q.` —
/// the catch-all arm advanced nothing, and `read_line` on a repeating stream
/// never produces `a`, `r`, `s` or `q`. An interactive command with nobody to
/// answer it now says so and stops.
#[test]
fn review_refuses_piped_stdin() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), minimal_review_toml()).unwrap();
    let journal_path = dir.path().join("march.journal");
    fs::write(&journal_path, PENDING_TX).unwrap();
    let before = fs::read(&journal_path).unwrap();

    let mut child = Command::new(glean_bin())
        .args(["review", "--dir", dir.path().to_str().unwrap()])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("failed to spawn glean review");

    // The `yes 'x' |` half of the transcript. The child exits without reading,
    // so this write may hit a closed pipe — that is the point, not a failure.
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(b"x\n".repeat(4096).as_slice());
    }

    let status = wait_within(&mut child, std::time::Duration::from_secs(2))
        .expect("glean review must terminate within 2s on a piped stdin, not loop");
    assert_eq!(status.code(), Some(2), "a refusal to prompt exits 2, like every prompt");

    let mut stderr = String::new();
    std::io::Read::read_to_string(child.stderr.as_mut().unwrap(), &mut stderr).unwrap();
    assert!(
        stderr.contains("glean review is interactive"),
        "stderr must redirect the caller to the scriptable commands:\n{stderr}",
    );

    assert_eq!(
        fs::read(&journal_path).unwrap(),
        before,
        "the journal must be byte-identical after a refused review",
    );
}

const CONFLICT_ORIGINAL: &str = "ORIGINAL CONTENT\n";
const CONFLICT_COPY: &str = "CONFLICT CONTENT\n";

/// Lay down the report's scratch directory: an original and its Syncthing
/// conflict copy. Returns `(original, conflict)`.
fn setup_conflict(dir: &std::path::Path) -> (std::path::PathBuf, std::path::PathBuf) {
    // A glean journal folder: resolving archives the losing copy under its
    // `.glean/` and records the act for `glean undo`.
    fs::write(dir.join("glean.toml"), "").unwrap();
    let original = dir.join("x.journal");
    let conflict = dir.join("x.sync-conflict-20260101-000000-ABCDEFG.journal");
    fs::write(&original, CONFLICT_ORIGINAL).unwrap();
    fs::write(&conflict, CONFLICT_COPY).unwrap();
    (original, conflict)
}

/// Report `t·F5`: `printf 'u\n' | glean resolve-conflict <file>` replaced a
/// journal with the conflict copy and deleted the only other copy of it, exit
/// 0. One byte on a pipe destroyed a file. The surface's single most
/// destructive command now refuses to act on an answer nobody typed.
#[test]
fn resolve_conflict_refuses_piped_stdin() {
    let dir = tempdir().unwrap();
    let (original, conflict) = setup_conflict(dir.path());

    let mut child = Command::new(glean_bin())
        .args(["resolve-conflict", conflict.to_str().unwrap()])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("failed to spawn glean resolve-conflict");

    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(b"u\n");
    }

    let status = wait_within(&mut child, std::time::Duration::from_secs(2))
        .expect("glean resolve-conflict must terminate within 2s");
    assert_eq!(status.code(), Some(2), "a refusal to prompt exits 2, like every prompt");

    let mut stderr = String::new();
    std::io::Read::read_to_string(child.stderr.as_mut().unwrap(), &mut stderr).unwrap();
    assert!(
        stderr.contains("refusing to prompt: stdin is not a terminal — pass --keep"),
        "stderr must name the scriptable flag:\n{stderr}",
    );

    assert_eq!(fs::read_to_string(&original).unwrap(), CONFLICT_ORIGINAL,
        "the original must be untouched");
    assert_eq!(fs::read_to_string(&conflict).unwrap(), CONFLICT_COPY,
        "the conflict copy must still exist, unchanged");
}

/// `--keep original` with the original gone would delete the only copy of
/// the journal. It refuses and points at `--keep conflict`, which restores it.
#[test]
fn resolve_conflict_keep_original_refuses_when_the_original_is_missing() {
    let dir = tempdir().unwrap();
    let (original, conflict) = setup_conflict(dir.path());
    fs::remove_file(&original).unwrap();
    let output = Command::new(glean_bin())
        .args(["resolve-conflict", conflict.to_str().unwrap(), "--keep", "original"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    let err = String::from_utf8_lossy(&output.stderr);
    assert!(err.contains("missing") && err.contains("--keep conflict"), "{err}");
    assert_eq!(fs::read_to_string(&conflict).unwrap(), CONFLICT_COPY, "the only copy survives");

    let output = Command::new(glean_bin())
        .args(["resolve-conflict", conflict.to_str().unwrap(), "--keep", "conflict"])
        .output()
        .unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    assert_eq!(fs::read_to_string(&original).unwrap(), CONFLICT_COPY, "restored from the copy");
}

/// The other half of `t·F5`: refusing a pipe is only humane if there is a way
/// to say what you meant. `--keep` is that way — an explicit choice, no
/// prompt, no terminal required.
#[test]
fn resolve_conflict_keep_flag_is_scriptable() {
    // `--keep original`: the conflict copy goes, the original stays.
    let dir = tempdir().unwrap();
    let (original, conflict) = setup_conflict(dir.path());
    let output = Command::new(glean_bin())
        .args(["resolve-conflict", conflict.to_str().unwrap(), "--keep", "original"])
        .output()
        .expect("failed to run glean resolve-conflict --keep original");
    assert!(output.status.success(), "stderr: {}", String::from_utf8_lossy(&output.stderr));
    assert_eq!(fs::read_to_string(&original).unwrap(), CONFLICT_ORIGINAL);
    assert!(!conflict.exists(), "the conflict copy must be deleted");

    // `--keep conflict`: the conflict copy replaces the original.
    let dir2 = tempdir().unwrap();
    let (original2, conflict2) = setup_conflict(dir2.path());
    let output2 = Command::new(glean_bin())
        .args(["resolve-conflict", conflict2.to_str().unwrap(), "--keep", "conflict"])
        .output()
        .expect("failed to run glean resolve-conflict --keep conflict");
    assert!(output2.status.success(), "stderr: {}", String::from_utf8_lossy(&output2.stderr));
    assert_eq!(fs::read_to_string(&original2).unwrap(), CONFLICT_COPY);
    assert!(!conflict2.exists(), "the conflict copy must be deleted");
}

/// WP-03: neither copy is destroyed — the loser is archived under
/// `.glean/conflicts/`, and `glean undo` (run from anywhere, with `--dir`)
/// puts both files back.
#[test]
fn resolve_conflict_archives_the_loser_and_undo_restores_both() {
    let dir = tempdir().unwrap();
    let (original, conflict) = setup_conflict(dir.path());
    let output = Command::new(glean_bin())
        .args(["resolve-conflict", conflict.to_str().unwrap(), "--keep", "conflict"])
        .output()
        .unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let out = String::from_utf8_lossy(&output.stdout);
    assert!(out.contains("Archived"), "{out}");
    let archived: Vec<_> = fs::read_dir(dir.path().join(".glean/conflicts")).unwrap().flatten().collect();
    assert_eq!(archived.len(), 1);
    assert_eq!(fs::read_to_string(archived[0].path()).unwrap(), CONFLICT_ORIGINAL, "the replaced original is kept");

    let output = Command::new(glean_bin())
        .args(["undo", "--dir", dir.path().to_str().unwrap()])
        .output()
        .unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    assert_eq!(fs::read_to_string(&original).unwrap(), CONFLICT_ORIGINAL);
    assert_eq!(fs::read_to_string(&conflict).unwrap(), CONFLICT_COPY);
}

/// A mistyped `--dir` must be named as a mistyped `--dir`. The terminal guard
/// sits early on purpose (nothing read, nothing rebuilt on the way to a
/// refusal), but "this command is interactive" is no answer to a bad path, so
/// the path is checked first — the same order `resolve-conflict` uses.
#[test]
fn review_names_a_bad_dir_before_refusing_a_pipe() {
    let output = Command::new(glean_bin())
        .args(["review", "--dir", "/nonexistent-glean-dir-xyz"])
        .output()
        .expect("failed to run glean review");

    assert_eq!(output.status.code(), Some(1), "must exit 1");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("/nonexistent-glean-dir-xyz"),
        "stderr must name the directory the caller typed:\n{stderr}",
    );
    assert!(
        !stderr.contains("is interactive"),
        "a bad --dir is not an interactivity problem:\n{stderr}",
    );
}

/// Persona run 2026-10 (rule 1): paid ahead printed "Balance -100.00", a raw
/// sign that reads as a debt. The CLI now words the row as the TUI and the
/// desktop do (core `TithingStatus::balance_line`), with a positive amount.
#[test]
fn tithing_balance_is_worded_never_a_negative_balance() {
    // $5000 at 0.8% owes $40; $50 was given — $10 paid ahead.
    let dir = tithing_dir("0.008", "income:salary");
    let (out, err, code) = run_in(dir.path(), &["tithing", "--year", "2026"]);
    assert_eq!(code, Some(0), "{err}");
    let row = out.lines().find(|l| l.starts_with("Paid ahead")).unwrap_or_else(|| panic!("{out}"));
    assert!(row.trim_end().ends_with("10.00"), "{row}");
    assert!(!out.contains("-10"), "no negative balance:\n{out}");

    // $5000 at 2% owes $100; $50 given — $50 still to give.
    let dir = tithing_dir("0.02", "income:salary");
    let (out, ..) = run_in(dir.path(), &["tithing", "--year", "2026"]);
    let row = out.lines().find(|l| l.starts_with("Still to give")).unwrap_or_else(|| panic!("{out}"));
    assert!(row.trim_end().ends_with("50.00"), "{row}");

    // --json keeps the raw balance (owed - paid), unchanged.
    let dir = tithing_dir("0.008", "income:salary");
    let (out, ..) = run_in(dir.path(), &["tithing", "--year", "2026", "--json"]);
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["balance"], "-10.00");
}

// ── link-reimbursement by query (leftovers item 3) ─────────────────────────

const LUNCH_FEB: &str = "\n2026-02-10 * Salad Place\n    ; glean-id: cccccccc-cccc-4ccc-8ccc-cccccccccccc\n    expenses:food:restaurants    $12.00\n    liabilities:credit:sample-card     -$12.00\n";  // made-up amount

fn link(dir: &std::path::Path, args: &[&str]) -> std::process::Output {
    Command::new(glean_bin())
        .args(["link-reimbursement", "--dir", dir.to_str().unwrap()])
        .args(args)
        .output()
        .unwrap()
}

#[test]
fn link_reimbursement_takes_a_query_for_each_side() {
    let dir = tempdir().unwrap();
    setup_reimbursement_dir(dir.path());
    let out = link(dir.path(), &["--child", "venmo", "--parent", "salad place"]);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let journal = fs::read_to_string(dir.path().join("march.journal")).unwrap();
    assert!(journal.contains("glean-reimbursement-of: aaaaaaaa-aaaa-4aaa-aaaa-aaaaaaaaaaaa"), "{journal}");
}

#[test]
fn an_ambiguous_reimbursement_query_lists_the_candidates_and_links_nothing() {
    let dir = tempdir().unwrap();
    setup_reimbursement_dir(dir.path());
    let path = dir.path().join("march.journal");
    let text = fs::read_to_string(&path).unwrap() + LUNCH_FEB;
    fs::write(&path, &text).unwrap();

    let out = link(dir.path(), &["--child", "venmo", "--parent", "salad place"]);
    assert_eq!(out.status.code(), Some(1));
    let listed = String::from_utf8_lossy(&out.stdout);
    assert!(listed.contains("aaaaaaaa-aaaa-4aaa-aaaa-aaaaaaaaaaaa") && listed.contains("cccccccc-cccc-4ccc-8ccc-cccccccccccc"),
        "both candidates, with their ids: {listed}");
    assert!(String::from_utf8_lossy(&out.stderr).contains("Nothing was linked"), "{}", String::from_utf8_lossy(&out.stderr));
    assert_eq!(fs::read_to_string(&path).unwrap(), text, "nothing written");

    // The shared filter narrows it; so does naming the id from the list.
    let out = link(dir.path(), &["--child", "venmo", "--parent", "salad place", "--month", "2026-03"]);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert!(fs::read_to_string(&path).unwrap().contains("glean-reimbursement-of: aaaaaaaa-aaaa-4aaa-aaaa-aaaaaaaaaaaa"));
}

#[test]
fn a_reimbursement_query_that_matches_nothing_says_so() {
    let dir = tempdir().unwrap();
    setup_reimbursement_dir(dir.path());
    let out = link(dir.path(), &["--child", "nothing like this", "--parent", "salad place"]);
    assert_eq!(out.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&out.stderr).contains("matches no transaction"), "{}", String::from_utf8_lossy(&out.stderr));
}
