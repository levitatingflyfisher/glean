//! Owner rule 1 on the CLI's human output: every amount is from the
//! household's side — money in positive, money out negative, a transfer
//! between your own accounts unsigned — never the category leg's sign.
//! (`--json` stays the double-entry transactions, unchanged.)

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

/// The four cases the persona run pinned: a paycheck, a grocery, a card
/// refund, and a card payment from checking.
pub const FOUR_CASES: &str = "\
2026-03-01 * PAYROLL DIRECT DEPOSIT
    ; glean-id: 10000000-0000-4000-8000-000000000001
    assets:checking:sample-bank            $5000.00
    income:salary                   -$5000.00

2026-03-02 * CORNER GROCERY
    ; glean-id: 10000000-0000-4000-8000-000000000002
    expenses:food:groceries           $125.00
    assets:checking:sample-bank            -$125.00

2026-03-03 * HOTEL REFUND
    ; glean-id: 10000000-0000-4000-8000-000000000003
    liabilities:credit:sample-card           $150.00
    expenses:travel                  -$150.00

2026-03-04 * AMEX PAYMENT THANK YOU
    ; glean-id: 10000000-0000-4000-8000-000000000004
    liabilities:credit:sample-card           $500.00
    assets:checking:sample-bank            -$500.00
";

fn data(tmp: &Path) -> PathBuf {
    let dir = tmp.join("h");
    std::fs::create_dir_all(dir.join("2026")).unwrap();
    std::fs::write(dir.join("glean.toml"), "[sync]\njournal_dir = \".\"\ncache_path = \":memory:\"\n").unwrap();
    std::fs::write(dir.join("2026/03-march.journal"), FOUR_CASES).unwrap();
    dir
}

fn run(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_glean")).arg("--dir").arg(dir).args(args).output().unwrap()
}

fn line_with<'a>(out: &'a str, payee: &str) -> &'a str {
    out.lines().find(|l| l.contains(payee)).unwrap_or_else(|| panic!("no {payee} line in:\n{out}"))
}

#[test]
fn search_prints_every_amount_from_the_households_side() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = data(tmp.path());
    let o = run(&dir, &["search", "--month", "2026-03"]);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let out = String::from_utf8_lossy(&o.stdout).into_owned();
    assert!(out.contains("money in +, money out −"), "says the convention:\n{out}");

    let pay = line_with(&out, "PAYROLL");
    assert!(pay.contains(" 5000.00 ") && !pay.contains("-5000"), "paycheck is +5000:\n{pay}");
    assert!(line_with(&out, "CORNER GROCERY").contains(" -125.00 "), "grocery is -125.00:\n{out}");  // made-up amount
    let refund = line_with(&out, "HOTEL REFUND");
    assert!(refund.contains(" 150.00 ") && !refund.contains("-150"), "a refund is money in:\n{refund}");
    // A card payment from checking moves money between your own accounts:
    // neither in nor out, an unsigned transfer naming both legs.
    let payment = line_with(&out, "AMEX PAYMENT");
    assert!(payment.contains("transfer 500.00"), "card payment reads as a transfer:\n{payment}");
    assert!(payment.contains("assets:checking:sample-bank → liabilities:credit:sample-card"), "{payment}");
}

#[test]
fn search_json_keeps_the_double_entry_postings() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = data(tmp.path());
    let o = run(&dir, &["search", "PAYROLL", "--json"]);
    let v: serde_json::Value = serde_json::from_slice(&o.stdout).unwrap();
    let legs = v[0]["postings"].as_array().unwrap();
    assert_eq!(legs[1]["account"], "income:salary");
    assert_eq!(legs[1]["amount"], "-5000.00", "the journal's own sign, unchanged");
    assert!(v[0].get("household").is_none(), "--json shape is unchanged");
}
