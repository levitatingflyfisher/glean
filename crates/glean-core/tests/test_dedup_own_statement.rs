//! `[import.dedup] own_statement_only`: for a listed account, an incoming row
//! matches only rows of its own source, or hand-entered rows.

use glean_core::journal_rewriter::void_transaction;
use glean_core::parser::config::parse_config_str;
use glean_core::store::GleanStore;
use std::fs;
use std::path::{Path, PathBuf};
use tempfile::{tempdir, TempDir};

const WALLET: &str = "assets:debit:wallet";

fn toml(dedup: &str) -> String {
    format!(r#"[tithing]
base_accounts = ["income:salary"]
exclude_accounts = []
rate = 0.10

[sync]
journal_dir = "."
cache_path = ":memory:"

[[import.custom_parser]]
slug = "wallet"
display_name = "Wallet"
header_contains = ["Wallet Date", "Wallet Amount"]
account = "{WALLET}"
date_column = "Wallet Date"
date_format = "%Y-%m-%d"
amount_column = "Wallet Amount"
payee_column = "Memo"
sign_convention = "bank_positive_inflow"

[[import.custom_parser]]
slug = "bank"
display_name = "Bank"
header_contains = ["Bank Date", "Bank Amount"]
account = "{WALLET}"
date_column = "Bank Date"
date_format = "%Y-%m-%d"
amount_column = "Bank Amount"
payee_column = "Memo"
sign_convention = "bank_positive_inflow"
{dedup}
"#)
}

const LISTED: &str = "[import.dedup]\nown_statement_only = [\"assets:debit:wallet\"]\n";
const OTHER: &str = "[import.dedup]\nown_statement_only = [\"assets:debit:elsewhere\"]\n";

/// The bank's export: the funding transfer into the wallet.
const BANK_CSV: &str = "Bank Date,Memo,Bank Amount\n2026-03-04,FUNDING TRANSFER,50.00\n";
/// The wallet's own export: only the same-day refund, for the same amount.
const REFUND_CSV: &str = "Wallet Date,Memo,Wallet Amount\n2026-03-04,REFUND,50.00\n";

struct Fx { dir: TempDir }

impl Fx {
    fn new(dedup: &str) -> Self {
        let dir = tempdir().unwrap();
        fs::write(dir.path().join("glean.toml"), toml(dedup)).unwrap();
        Fx { dir }
    }
    fn file(&self, name: &str, text: &str) -> PathBuf {
        let p = self.dir.path().join(name);
        fs::write(&p, text).unwrap();
        p
    }
    fn store(&self) -> GleanStore { GleanStore::from_dir(self.dir.path()).unwrap() }
    fn import(&self, name: &str, text: &str) -> usize {
        let mut store = self.store();
        let p = store.import_preview(&self.file(name, text)).unwrap();
        let n = p.new_transactions.len();
        store.import_commit(&p).unwrap();
        n
    }
}

#[test]
fn default_matches_any_source_so_the_refund_is_skipped() {
    let fx = Fx::new("");
    assert_eq!(fx.import("bank.csv", BANK_CSV), 1);
    let p = fx.store().import_preview(&fx.file("wallet.csv", REFUND_CSV)).unwrap();
    assert_eq!(p.new_transactions.len(), 0);
    assert_eq!(p.duplicates.len(), 1);
    assert_eq!(p.duplicates[0].existing_source.as_deref(), Some("bank-csv"));
}

#[test]
fn listed_account_imports_the_refund_beside_a_funding_transfer() {
    let fx = Fx::new(LISTED);
    assert_eq!(fx.import("bank.csv", BANK_CSV), 1);
    let p = fx.store().import_preview(&fx.file("wallet.csv", REFUND_CSV)).unwrap();
    assert_eq!(p.new_transactions.len(), 1);
    assert!(p.duplicates.is_empty());
}

#[test]
fn listed_account_reimport_skips_every_row() {
    let fx = Fx::new(LISTED);
    assert_eq!(fx.import("bank.csv", BANK_CSV), 1);
    assert_eq!(fx.import("wallet.csv", REFUND_CSV), 1);
    let p = fx.store().import_preview(&fx.file("wallet.csv", REFUND_CSV)).unwrap();
    assert_eq!(p.new_transactions.len(), 0);
    assert_eq!(p.duplicates.len(), 1);
    assert_eq!(p.duplicates[0].existing_source, None, "same source: nothing to name");
    let p = fx.store().import_preview(&fx.file("bank.csv", BANK_CSV)).unwrap();
    assert_eq!(p.new_transactions.len(), 0);
}

#[test]
fn listed_account_still_matches_a_hand_entered_row() {
    let fx = Fx::new(LISTED);
    fs::write(fx.dir.path().join("2026-03.journal"), format!(
        "2026-03-04 * Hand entered refund\n    ; glean-id: 10000000-0000-4000-8000-000000000001\n    {WALLET}  $50.00\n    income:uncategorized  -$50.00\n"
    )).unwrap();
    let p = fx.store().import_preview(&fx.file("wallet.csv", REFUND_CSV)).unwrap();
    assert_eq!(p.new_transactions.len(), 0);
    assert_eq!(p.duplicates.len(), 1);
}

#[test]
fn an_unlisted_account_keeps_cross_source_matching() {
    let fx = Fx::new(OTHER);
    assert_eq!(fx.import("bank.csv", BANK_CSV), 1);
    let p = fx.store().import_preview(&fx.file("wallet.csv", REFUND_CSV)).unwrap();
    assert_eq!(p.new_transactions.len(), 0);
}

fn journals(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for e in fs::read_dir(dir).unwrap().flatten() {
        let p = e.path();
        if p.is_dir() { out.extend(journals(&p)); }
        else if p.extension().is_some_and(|x| x == "journal") { out.push(p); }
    }
    out
}

fn void_everything(dir: &Path) {
    for path in journals(dir) {
        let text = fs::read_to_string(&path).unwrap();
        let id = text.lines().find_map(|l| l.trim().strip_prefix("; glean-id:")).unwrap().trim().parse().unwrap();
        let out = void_transaction(&text, id, "2026-03-10".parse().unwrap(), "test", "j").unwrap();
        fs::write(&path, out).unwrap();
    }
}

#[test]
fn voided_rows_follow_the_same_rule() {
    // Default: another source's voided row blocks the wallet row.
    let fx = Fx::new("");
    fx.import("bank.csv", BANK_CSV);
    void_everything(fx.dir.path());
    let p = fx.store().import_preview(&fx.file("wallet.csv", REFUND_CSV)).unwrap();
    assert_eq!((p.new_transactions.len(), p.duplicates.len()), (0, 1), "{:?}", p.duplicates);
    assert!(p.duplicates[0].voided);

    // Listed: it does not; and the account's own voided row still blocks.
    let fx = Fx::new(LISTED);
    fx.import("bank.csv", BANK_CSV);
    void_everything(fx.dir.path());
    let p = fx.store().import_preview(&fx.file("wallet.csv", REFUND_CSV)).unwrap();
    assert_eq!((p.new_transactions.len(), p.duplicates.len()), (1, 0));

    let fx = Fx::new(LISTED);
    fx.import("wallet.csv", REFUND_CSV);
    void_everything(fx.dir.path());
    let p = fx.store().import_preview(&fx.file("wallet.csv", REFUND_CSV)).unwrap();
    assert_eq!((p.new_transactions.len(), p.duplicates.len()), (0, 1));
    assert!(p.duplicates[0].voided);
}

#[test]
fn the_option_parses_and_defaults_empty() {
    let c = parse_config_str(&toml(LISTED)).unwrap();
    assert_eq!(c.import.dedup.own_statement_only, vec![WALLET.to_string()]);
    let c = parse_config_str(&toml("")).unwrap();
    assert!(c.import.dedup.own_statement_only.is_empty());
}
