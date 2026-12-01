//! Investing is saving: money moved from an on-budget account into an
//! off-budget investment (a brokerage, an IRA, a 401k, an HSA) is kept money,
//! not a big purchase. A physical asset (a car, a house) stays one.

use std::path::Path;
use std::process::{Command, Output};

fn run(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_glean")).arg("--dir").arg(dir).args(args).output().unwrap()
}

fn out(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).into_owned()
}

fn ledger(accounts: &str, journal: &str) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("glean.toml"), "[sync]\njournal_dir = \".\"\n").unwrap();
    std::fs::write(dir.path().join("accounts.journal"), accounts).unwrap();
    std::fs::write(dir.path().join("2026.journal"), journal).unwrap();
    dir
}

const PLAIN: &str = "\
2026-01-05 * Payroll
    ; glean-id: 10000000-0000-4000-8000-000000000001
    assets:checking  $5000.00
    income:salary  -$5000.00

2026-01-10 * Market
    ; glean-id: 10000000-0000-4000-8000-000000000002
    expenses:food:groceries  $450.00
    liabilities:credit:visa  -$450.00

2026-01-15 * Rent
    ; glean-id: 10000000-0000-4000-8000-000000000003
    expenses:housing:rent  $1800.00
    assets:checking  -$1800.00

2026-01-20 * To savings
    ; glean-id: 10000000-0000-4000-8000-000000000004
    assets:savings  $1000.00
    assets:checking  -$1000.00

2026-01-25 * Visa autopay
    ; glean-id: 10000000-0000-4000-8000-000000000005
    liabilities:credit:visa  $450.00
    assets:checking  -$450.00
";

/// A ledger with no off-budget account reads exactly as it did before
/// investing was told apart from a big purchase. The expected text was taken
/// from `glean status` at fdf3438, before the change.
#[test]
fn plain_status_is_unchanged_for_a_ledger_with_no_off_budget_transfers() {
    let d = ledger("account assets:checking\naccount assets:savings\naccount liabilities:credit:visa\n", PLAIN);
    let o = run(d.path(), &["status", "--month", "2026-01"]);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    assert_eq!(
        out(&o),
        "\
=== 2026 01 ===

Income            5000.00
Expenses          2250.00
─────────────────────
Cash Flow         2750.00
Savings Rate        55.0%
Net Worth         2750.00

=== Tithing 2026 ===
Tithing off — [tithing] rate is 0 in glean.toml.
Paid                    0  (expenses:giving:tithing)
"
    );
}

#[test]
fn status_shows_a_brokerage_deposit_as_kept_and_a_car_as_a_big_purchase() {
    let accounts = "account assets:checking\naccount assets:investments:brokerage\n    ; glean-is-budgeted: false\n\
                    account assets:vehicle\n    ; glean-is-budgeted: false\n";
    let j = "\
2026-01-05 * Payroll
    ; glean-id: 10000000-0000-4000-8000-000000000001
    assets:checking  $5000.00
    income:salary  -$5000.00

2026-01-10 * To brokerage
    ; glean-id: 10000000-0000-4000-8000-000000000002
    assets:investments:brokerage  $2000.00
    assets:checking  -$2000.00
";
    let d = ledger(accounts, j);
    let s = out(&run(d.path(), &["status", "--month", "2026-01"]));
    assert!(!s.contains("Big purchases"), "{s}");
    assert!(s.contains("Savings Rate         100%"), "{s}");

    let car = format!("{j}\n2026-01-20 * Valley Auto\n    ; glean-id: 10000000-0000-4000-8000-000000000003\n    assets:vehicle  $1000.00\n    assets:checking  -$1000.00\n");
    let d = ledger(accounts, &car);
    let s = out(&run(d.path(), &["status", "--month", "2026-01"]));
    assert!(s.contains("Big purchases     1000.00"), "{s}");
    assert!(s.contains("Savings Rate        80.0%"), "{s}");
}
