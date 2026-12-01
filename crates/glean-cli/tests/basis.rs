//! `--basis paid|spread` — one switch for how report commands count money,
//! carried in the shared filter flags.

use std::path::Path;
use std::process::{Command, Output};

fn run(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_glean")).arg("--dir").arg(dir).args(args).output().unwrap()
}

fn out(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).into_owned()
}

fn err(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}

/// Pay, a six-month insurance bill tagged `spread: 6m`, and a car bought
/// into an off-budget tracking account.
fn ledger() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("glean.toml"), "[sync]\njournal_dir = \".\"\n").unwrap();
    std::fs::write(
        dir.path().join("accounts.journal"),
        "account assets:checking\naccount assets:vehicle:car\n    ; glean-is-budgeted: false\n",
    )
    .unwrap();
    std::fs::write(
        dir.path().join("2026.journal"),
        "\
2026-01-05 * Payroll
    ; glean-id: 10000000-0000-4000-8000-000000000001
    assets:checking  $5000.00
    income:salary  -$5000.00

2026-01-12 * Insurance, six months
    ; glean-id: 10000000-0000-4000-8000-000000000002
    expenses:insurance  $1080.00  ; spread: 6m
    assets:checking  -$1080.00

2026-01-20 * Valley Auto
    ; glean-id: 10000000-0000-4000-8000-000000000003
    assets:vehicle:car  $14000.00  ; life: 8y
    assets:checking  -$14000.00
",
    )
    .unwrap();
    dir
}

#[test]
fn as_paid_is_the_default_and_shows_the_car_as_a_big_purchase() {
    let d = ledger();
    let o = run(d.path(), &["status", "--month", "2026-01"]);
    assert!(o.status.success(), "{}", err(&o));
    let s = out(&o);
    assert!(s.contains("Expenses          1080.00"), "{s}");
    assert!(s.contains("Big purchases    14000.00"), "{s}");
    assert!(s.contains("Cash Flow       -10080.00"), "{s}");
    assert!(!s.contains("Counting"), "the default reads as it always has: {s}");
}

#[test]
fn spread_counts_a_slice_of_each_and_says_cash_flow_no_longer_ties_to_net_worth() {
    let d = ledger();
    let o = run(d.path(), &["status", "--month", "2026-01", "--basis", "spread"]);
    assert!(o.status.success(), "{}", err(&o));
    let s = out(&o);
    assert!(s.contains("Counting     Spread out (accrual)"), "{s}");
    assert!(s.contains("will not equal the change in net worth"), "{s}");
    // 1080 / 6 + 14000 / 96
    assert!(s.contains("Expenses           325.83"), "{s}");  // made-up amount  // made-up amount
    assert!(!s.contains("Big purchases"), "{s}");

    let j = run(d.path(), &["status", "--month", "2026-01", "--basis", "spread", "--json"]);
    let v: serde_json::Value = serde_json::from_str(&out(&j)).unwrap();
    assert_eq!(v["basis"], "spread");
    assert!(v["basis_note"].as_str().unwrap().contains("net worth"));
    assert_eq!(v["expenses"], "325.83");  // made-up amount  // made-up amount
}

#[test]
fn net_worth_is_the_same_under_both_bases() {
    let d = ledger();
    let nw = |b: &str| {
        let o = run(d.path(), &["status", "--month", "2026-01", "--basis", b, "--json"]);
        serde_json::from_str::<serde_json::Value>(&out(&o)).unwrap()["net_worth"].clone()
    };
    assert_eq!(nw("paid"), nw("spread"));
}

#[test]
fn the_basis_reaches_scoped_reports_too() {
    let d = ledger();
    let o = run(d.path(), &["status", "--year", "2026", "--basis", "spread", "--json"]);
    assert!(o.status.success(), "{}", err(&o));
    let v: serde_json::Value = serde_json::from_str(&out(&o)).unwrap();
    // Six insurance slices, twelve car slices from January.
    assert_eq!(v["expenses"], "2829.96");  // made-up amount  // made-up amount
    let o = run(d.path(), &["tag", "list", "--basis", "paid", "--json"]);
    assert!(o.status.success(), "{}", err(&o));
}

#[test]
fn a_command_that_lists_transactions_refuses_basis() {
    let d = ledger();
    for cmd in [vec!["export"], vec!["search", "car"], vec!["review"]] {
        let mut args = cmd.clone();
        args.extend(["--basis", "spread"]);
        let o = run(d.path(), &args);
        assert_eq!(o.status.code(), Some(2), "{cmd:?}: {}", err(&o));
        assert!(err(&o).contains("--basis changes how money is counted"), "{}", err(&o));
    }
}

#[test]
fn a_sale_reads_as_money_back() {
    let d = ledger();
    let j = d.path().join("2026.journal");
    let mut s = std::fs::read_to_string(&j).unwrap();
    s.push_str("\n2026-02-10 * Sold the car\n    ; glean-id: 10000000-0000-4000-8000-000000000004\n    assets:checking  $9000.00\n    assets:vehicle:car  -$9000.00\n");
    std::fs::write(&j, s).unwrap();
    let o = run(d.path(), &["status", "--month", "2026-02"]);
    assert!(out(&o).contains("Money back        9000.00"), "{}", out(&o));
    assert!(!out(&o).contains("Big purchases"), "{}", out(&o));
    let o = run(d.path(), &["status", "--month", "2026-02", "--json"]);
    let v: serde_json::Value = serde_json::from_str(&out(&o)).unwrap();
    assert_eq!(v["money_back"], "9000.00");
}

#[test]
fn an_unknown_basis_is_a_usage_error() {
    let d = ledger();
    let o = run(d.path(), &["status", "--basis", "lifo"]);
    assert_eq!(o.status.code(), Some(2));
    assert!(err(&o).contains("use paid or spread"), "{}", err(&o));
}

#[test]
fn status_warns_on_stderr_about_a_transaction_tag_it_cannot_place() {
    let d = ledger();
    let j = d.path().join("2026.journal");
    let mut s = std::fs::read_to_string(&j).unwrap();
    s.push_str("\n2026-01-25 * Two trailers  ; life: 5y\n    ; glean-id: 10000000-0000-4000-8000-000000000009\n    assets:vehicle:car  $1000.00\n    assets:vehicle:boat  $1000.00\n    assets:checking  -$2000.00\n");
    std::fs::write(&j, s).unwrap();
    let o = run(d.path(), &["status", "--month", "2026-01"]);
    assert!(o.status.success(), "{}", err(&o));
    assert!(err(&o).contains("warning:") && err(&o).contains("(Two trailers): `life: 5y`"), "{}", err(&o));
    assert!(!out(&o).contains("warning"), "stdout stays the report");
    let j = run(d.path(), &["status", "--month", "2026-01", "--json"]);
    let v: serde_json::Value = serde_json::from_str(&out(&j)).unwrap();
    assert_eq!(v["warnings"][0]["payee"], "Two trailers");
    // A clean ledger has no warnings key at all.
    let clean = ledger();
    let c = run(clean.path(), &["status", "--month", "2026-01", "--json"]);
    let v: serde_json::Value = serde_json::from_str(&out(&c)).unwrap();
    assert!(v.get("warnings").is_none());
    assert!(err(&run(clean.path(), &["status", "--month", "2026-01"])).is_empty());
}

/// A year rebuilt from old spreadsheets: every line against `equity:history`
/// (no tag needed — the name decides), plus a year-end bridge into savings.
#[test]
fn status_counts_history_lines_as_paid() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("glean.toml"), "[sync]\njournal_dir = \".\"\n").unwrap();
    std::fs::write(dir.path().join("accounts.journal"), "account assets:savings\naccount equity:history\n").unwrap();
    std::fs::write(
        dir.path().join("2024.journal"),
        "\
2024-01-15 ! Acme payroll
    ; glean-id: 00000000-0000-4000-c000-000000000001
    income:salary  -$5000.00
    equity:history  $5000.00

2024-03-05 ! Safeway
    ; glean-id: 00000000-0000-4000-c000-000000000002
    expenses:food:groceries  $120.00
    equity:history  -$120.00

2024-12-31 ! History bridge
    ; glean-id: 00000000-0000-4000-c000-000000000003
    assets:savings  -$900.00
    equity:history  $900.00
",
    )
    .unwrap();
    let o = run(dir.path(), &["status", "--year", "2024"]);
    assert!(o.status.success(), "{}", err(&o));
    let s = out(&o);
    assert!(s.contains("Income            5000.00"), "{s}");
    assert!(s.contains("Expenses           120.00"), "{s}");
    assert!(s.contains("Cash Flow         4880.00"), "{s}");
    assert!(!s.contains("Big purchases"), "the bridge is a transfer: {s}");
}

#[test]
fn spread_end_settles_the_rest_of_a_spread_in_its_month_and_a_bad_one_warns() {
    let d = ledger();
    let j = d.path().join("2026.journal");
    let s = std::fs::read_to_string(&j).unwrap().replace("; spread: 6m", "; spread: 6m, spread-end: 2026-03");
    std::fs::write(&j, s).unwrap();
    let month = |m: &str| {
        let o = run(d.path(), &["status", "--month", m, "--basis", "spread", "--json"]);
        assert!(o.status.success(), "{}", err(&o));
        assert!(err(&o).is_empty(), "{}", err(&o));
        serde_json::from_str::<serde_json::Value>(&out(&o)).unwrap()["expenses"].clone()
    };
    // Insurance 180 a month, the car 145.83; cancelled in March: 1080 − 360.  made-up amount  made-up amount
    assert_eq!(month("2026-02"), "325.83");  // made-up amount  // made-up amount
    assert_eq!(month("2026-03"), "865.83");  // made-up amount  // made-up amount
    assert_eq!(month("2026-04"), "145.83");  // made-up amount  // made-up amount

    let s = std::fs::read_to_string(&j).unwrap().replace("spread-end: 2026-03", "spread-end: March");
    std::fs::write(&j, s).unwrap();
    let o = run(d.path(), &["status", "--month", "2026-03", "--basis", "spread"]);
    assert!(o.status.success(), "{}", err(&o));
    assert!(err(&o).contains("warning:") && err(&o).contains("`spread-end: March`"), "{}", err(&o));
    assert!(out(&o).contains("Expenses           325.83"), "ignored: {}", out(&o));  // made-up amount  // made-up amount
}
