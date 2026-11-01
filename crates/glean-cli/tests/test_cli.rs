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

#[test]
fn review_no_unreviewed_says_nothing_to_review() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), minimal_review_toml()).unwrap();

    let output = std::process::Command::new(glean_bin())
        .args(["review", "--dir", dir.path().to_str().unwrap()])
        .output()
        .expect("failed to run glean review");

    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(output.status.success(), "stderr: {}", String::from_utf8_lossy(&output.stderr));
    assert!(stdout.contains("No unreviewed transactions"));
}

#[test]
fn review_quit_immediately_shows_transactions() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), minimal_review_toml()).unwrap();
    fs::write(dir.path().join("march.journal"), PENDING_TX).unwrap();

    let mut child = std::process::Command::new(glean_bin())
        .args(["review", "--dir", dir.path().to_str().unwrap()])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("failed to spawn");

    child
        .stdin
        .as_mut()
        .unwrap()
        .write_all(b"q\n")
        .unwrap();
    let output = child.wait_with_output().unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);

    assert!(output.status.success(), "stderr: {}", String::from_utf8_lossy(&output.stderr));
    assert!(stdout.contains("Unreviewed Transactions"), "header must appear:\n{stdout}");
    assert!(stdout.contains("Test Merchant"), "payee must appear:\n{stdout}");
}

#[test]
fn review_accept_marks_transaction_as_reviewed() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), minimal_review_toml()).unwrap();
    let journal_path = dir.path().join("march.journal");
    fs::write(&journal_path, PENDING_TX).unwrap();

    let mut child = std::process::Command::new(glean_bin())
        .args(["review", "--dir", dir.path().to_str().unwrap()])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("failed to spawn");

    child
        .stdin
        .as_mut()
        .unwrap()
        .write_all(b"a\n")
        .unwrap();
    let output = child.wait_with_output().unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);

    assert!(output.status.success(), "stderr: {}", String::from_utf8_lossy(&output.stderr));
    assert!(
        stdout.contains("All transactions reviewed!"),
        "must complete:\n{stdout}"
    );

    let content = fs::read_to_string(&journal_path).unwrap();
    assert!(content.contains("2026-03-05 * Test Merchant"), "flag must be *");
}

#[test]
fn review_skip_leaves_transaction_unreviewed() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), minimal_review_toml()).unwrap();
    let journal_path = dir.path().join("march.journal");
    fs::write(&journal_path, PENDING_TX).unwrap();

    let mut child = std::process::Command::new(glean_bin())
        .args(["review", "--dir", dir.path().to_str().unwrap()])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("failed to spawn");

    // Skip the transaction, then quit
    child
        .stdin
        .as_mut()
        .unwrap()
        .write_all(b"s\nq\n")
        .unwrap();
    let _ = child.wait_with_output().unwrap();

    let content = fs::read_to_string(&journal_path).unwrap();
    assert!(content.contains("2026-03-05 ! Test Merchant"), "flag must still be !");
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
    assert!(stdout.starts_with("date,payee,"), "missing CSV header");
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

#[test]
fn add_transaction_appears_in_review_queue() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), minimal_review_toml()).unwrap();

    // Add a transaction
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

    // It should appear in the review queue (reviewed=false)
    let mut child = Command::new(glean_bin())
        .args(["review", "--dir", dir.path().to_str().unwrap()])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn().unwrap();
    if let Some(mut stdin) = child.stdin.take() {
        stdin.write_all(b"q\n").unwrap();
    }
    let out = child.wait_with_output().unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("Test Store"), "transaction not in review queue");
}

// ── link-reimbursement ───────────────────────────────────────────────────────

fn setup_reimbursement_dir(dir: &std::path::Path) {
    fs::write(dir.join("glean.toml"), minimal_review_toml()).unwrap();
    fs::write(
        dir.join("march.journal"),
        "2026-03-14 * Salad Place\n    \
         ; glean-id: aaaaaaaa-aaaa-4aaa-aaaa-aaaaaaaaaaaa\n    \
         expenses:food:restaurants    $60.00\n    \
         liabilities:credit:amex     -$60.00\n\n\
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
    liabilities:credit:amex            -$125.50

2026-03-06 ! Beanery
    ; glean-id: 22222222-2222-4222-b222-222222222222
    expenses:food:restaurants            $5.00
    liabilities:credit:amex            -$5.00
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
