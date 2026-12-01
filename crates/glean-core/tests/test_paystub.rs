//! Paystub import: synthetic stubs in every supported layout, read, booked
//! and reconciled. Every name, bank and number in the fixtures is invented.

use glean_core::importer::paystub::{
    build_paystub_transaction, detect_paystub, parse_paystub, Paystub, PaystubLayout, Section,
};
use glean_core::models::config::PaystubConfig;
use glean_core::models::transaction::Transaction;
use rust_decimal::Decimal;
use rust_decimal_macros::dec;

fn fixture(name: &str) -> String {
    let path = format!("{}/tests/sample/import/{name}", env!("CARGO_MANIFEST_DIR"));
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"))
}

fn read(name: &str) -> Paystub {
    let text = fixture(name);
    let layout = detect_paystub(&text).unwrap_or_else(|| panic!("{name} not detected"));
    parse_paystub(layout, &text).unwrap_or_else(|e| panic!("{name}: {e}"))
}

fn cfg() -> PaystubConfig {
    let mut c = PaystubConfig {
        person: Some("sam".into()),
        deposit_account: Some("assets:checking:main".into()),
        ..Default::default()
    };
    c.distribution.insert("First Example".into(), "assets:checking:first".into());
    c.distribution.insert("Example Trust".into(), "assets:checking:main".into());
    c
}

fn book(name: &str) -> Transaction {
    build_paystub_transaction(&read(name), &cfg(), name).unwrap_or_else(|e| panic!("{name}: {e}")).tx
}

fn on(tx: &Transaction, acct: &str) -> Decimal { tx.amount_on(acct) }

fn date(s: &str) -> chrono::NaiveDate { s.parse().unwrap() }

fn balanced(tx: &Transaction) {
    assert_eq!(tx.postings.iter().map(|p| p.amount).sum::<Decimal>(), Decimal::ZERO, "{:#?}", tx.postings);
}

#[test]
fn rippling_v1_with_the_summary_in_the_right_pane() {
    let s = read("paystub_rippling_v1_2025.txt");
    assert_eq!(s.layout, PaystubLayout::RipplingV1);
    assert_eq!(s.pay_date, date("2025-09-26"));
    assert_eq!(s.period, Some((date("2025-09-06"), date("2025-09-19"))));
    assert_eq!(s.employer.as_deref(), Some("EXAMPLE ROBOTICS INC"));
    assert_eq!(s.current.net, Some(dec!(7951.00))); // made-up amount
    // Wrapped right-pane labels are joined; employer taxes are not read.
    assert!(s.lines.iter().any(|l| l.label == "Long Term Disability Deductions"));
    assert!(s.lines.iter().any(|l| l.label == "Life Deductions (Imputed-Earning)"));
    assert!(!s.lines.iter().any(|l| l.label.contains("Employer")));

    let tx = book("paystub_rippling_v1_2025.txt");
    balanced(&tx);
    assert_eq!(on(&tx, "income:salary:sam"), dec!(-12000.00), "salary + bonus + relocation bonus");
    assert_eq!(on(&tx, "expenses:taxes:payroll:federal"), dec!(2500.00));
    assert_eq!(on(&tx, "expenses:taxes:payroll:state"), dec!(528.00)); // made-up amount
    assert_eq!(on(&tx, "expenses:taxes:payroll:state-leave"), dec!(54.00)); // made-up amount
    assert_eq!(on(&tx, "expenses:insurance:health"), dec!(40.00));
    assert_eq!(on(&tx, "expenses:insurance:life"), dec!(9.00));
    assert_eq!(on(&tx, "assets:checking:main"), dec!(7951.00)); // made-up amount
}

#[test]
fn rippling_v1_with_a_full_width_summary_and_penny_corrections() {
    let s = read("paystub_rippling_v1_2026.txt");
    assert_eq!(s.layout, PaystubLayout::RipplingV1);
    assert_eq!(s.pay_date, date("2026-02-27"));
    assert_eq!(s.current.net, Some(dec!(2056.01))); // made-up amount
    let adj: Vec<_> = s.lines.iter().filter(|l| l.section == Section::Adjustment).map(|l| l.current).collect();
    assert_eq!(adj.iter().copied().sum::<Decimal>(), dec!(0.01), "+0.02 additional payment, −0.01 advance deduction: {adj:?}");
    assert!(s.lines.iter().any(|l| l.label == "Colorado Paid Family and Medical Leave - Employee"));

    let tx = book("paystub_rippling_v1_2026.txt");
    balanced(&tx);
    assert_eq!(on(&tx, "income:salary:sam"), dec!(-4000.00));
    assert_eq!(on(&tx, "assets:retirement:401k:roth"), dec!(400.00));
    assert_eq!(on(&tx, "assets:retirement:401k:aftertax"), dec!(300.00));
    assert_eq!(on(&tx, "assets:hsa"), dec!(200.00));
    assert_eq!(on(&tx, "expenses:professional:legal-plan"), dec!(8.00));
    assert_eq!(on(&tx, "expenses:taxes:payroll:state-leave"), dec!(18.00)); // made-up amount
    assert_eq!(on(&tx, "expenses:taxes:payroll:adjustments"), dec!(-0.01));
    assert_eq!(on(&tx, "assets:checking:main"), dec!(2056.01)); // made-up amount
}

#[test]
fn rippling_v2() {
    let s = read("paystub_rippling_v2.txt");
    assert_eq!(s.layout, PaystubLayout::RipplingV2);
    assert_eq!(s.pay_date, date("2026-07-31"));
    assert_eq!(s.period, Some((date("2026-07-11"), date("2026-07-24"))));
    assert_eq!(s.employer.as_deref(), Some("Example Robotics Inc"));
    assert!(s.lines.iter().any(|l| l.label == "Roth 401(K) - FIDELITY Plan"));
    assert!(s.lines.iter().any(|l| l.label == "Expense Reimbursement (Taxable)"));
    let ytd = s.lines.iter().find(|l| l.label == "Salary").unwrap().ytd;
    assert_eq!(ytd, Some(dec!(60000.00)));

    let tx = book("paystub_rippling_v2.txt");
    balanced(&tx);
    assert_eq!(on(&tx, "income:salary:sam"), dec!(-4000.00));
    assert_eq!(on(&tx, "income:reimbursement"), dec!(-150.25)); // made-up amount
    assert_eq!(on(&tx, "income:rsu"), dec!(0), "a YTD-only RSU line books nothing");
    assert_eq!(on(&tx, "assets:retirement:401k:roth"), dec!(1000.00));
    assert_eq!(on(&tx, "assets:retirement:401k:aftertax"), dec!(750.00));
    assert_eq!(on(&tx, "expenses:taxes:payroll:social-security"), dec!(257.32)); // made-up amount
    assert_eq!(on(&tx, "assets:checking:main"), s.current.net.unwrap());
}

// Rippling's quarterly tax reconciliation prints as a SUMMARY row
// ("Additional Tax from Quarterly $0.02") outside the Taxes total and
// takes it from the net; it is booked as a payroll tax correction.
#[test]
fn rippling_v2_quarterly_tax_correction_is_taken_from_the_net() {
    let s = read("paystub_rippling_v2_quarterly_tax.txt");
    let adj: Vec<_> = s.lines.iter().filter(|l| l.section == Section::Adjustment).collect();
    assert_eq!(adj.len(), 1, "{:?}", s.lines);
    assert_eq!((adj[0].label.as_str(), adj[0].current), ("Additional Tax from Quarterly", dec!(-0.02)));

    let tx = book("paystub_rippling_v2_quarterly_tax.txt");
    balanced(&tx);
    assert_eq!(on(&tx, "expenses:taxes:payroll:adjustments"), dec!(0.02));
    assert_eq!(on(&tx, "assets:checking:main"), dec!(1048.73)); // made-up amount
}

#[test]
fn rippling_v2_rsu_only_stub_keeps_its_taxes_separate() {
    let tx = book("paystub_rippling_v2_rsu.txt");
    balanced(&tx);
    assert_eq!(tx.date, date("2026-08-07"));
    assert_eq!(on(&tx, "income:rsu"), dec!(-2000.00));
    assert_eq!(on(&tx, "expenses:taxes:rsu:federal"), dec!(440.00));
    assert_eq!(on(&tx, "expenses:taxes:rsu:state"), dec!(88.00)); // made-up amount
    assert_eq!(on(&tx, "expenses:taxes:rsu:social-security"), dec!(124.00)); // made-up amount
    assert!(tx.postings.iter().all(|p| !p.account.starts_with("expenses:taxes:payroll")));
    assert_eq!(on(&tx, "assets:checking:main"), dec!(1310.00));
}

// A non-taxable reimbursement ("Benefits Reimbursement") is paid outside
// gross pay: Rippling adds it to the net and prints it as its own SUMMARY row.
// The taxable "Expense Reimbursement (Taxable)" stays inside gross.
const REIMB: &str = "paystub_rippling_v2_reimbursement.txt";

fn reimb_cfg() -> PaystubConfig {
    PaystubConfig { reimbursement_account: Some("expenses:benefits:reimbursed".into()), ..cfg() }
}

#[test]
fn rippling_v2_benefits_reimbursement_is_outside_gross() {
    let s = read(REIMB);
    assert_eq!(s.pay_date, date("2026-08-14"));
    let r: Vec<_> = s.lines.iter().filter(|l| l.section == Section::Reimbursement).collect();
    assert_eq!(r.len(), 1, "{:?}", s.lines);
    assert_eq!((r[0].label.as_str(), r[0].current, r[0].ytd), ("Benefits Reimbursement", dec!(300.00), Some(dec!(300.00))));
    let taxable = s.lines.iter().find(|l| l.label == "Expense Reimbursement (Taxable)").unwrap();
    assert_eq!((taxable.section, taxable.current), (Section::Earning, dec!(150.25)), "taxable stays in gross"); // made-up amount
    assert_eq!(s.current.reimbursements, Some(dec!(300.00)));
    assert_eq!(s.ytd.reimbursements, Some(dec!(300.00)));
    assert_eq!(s.current.net, Some(dec!(1348.75))); // made-up amount

    let tx = build_paystub_transaction(&s, &reimb_cfg(), REIMB).unwrap().tx;
    balanced(&tx);
    assert_eq!(on(&tx, "expenses:benefits:reimbursed"), dec!(-300.00));
    let p = tx.postings.iter().find(|p| p.account == "expenses:benefits:reimbursed").unwrap();
    assert_eq!(p.tags, vec!["Benefits Reimbursement".to_string()], "the stub's label is the posting's comment");
    assert_eq!(on(&tx, "income:reimbursement"), dec!(-150.25)); // made-up amount
    assert_eq!(on(&tx, "income:salary:sam"), dec!(-4000.00));
    assert_eq!(on(&tx, "assets:checking:main"), dec!(1348.75)); // made-up amount
}

#[test]
fn a_reimbursement_without_reimbursement_account_names_the_key() {
    let e = build_paystub_transaction(&read(REIMB), &cfg(), REIMB).unwrap_err().to_string();
    assert!(e.contains("reimbursement_account") && e.contains("Benefits Reimbursement"), "{e}");
}

#[test]
fn reimbursement_lines_are_checked_against_the_summary() {
    let text = fixture(REIMB).replacen("Reimbursements            $300.00", "Reimbursements            $301.00", 1); // made-up amount
    let e = parse_paystub(detect_paystub(&text).unwrap(), &text).unwrap_err().to_string();
    assert!(e.contains("reimbursement") && e.contains("301.00") && e.contains("300.00"), "{e}"); // made-up amount
}

// Rippling names no bank: each deposit is a SUMMARY line "Acct# ...NNN
// Trace: … $amount". The trace number or the amount may run into the label.
const SPLIT: &str = "paystub_rippling_v2_split.txt";

fn split_cfg() -> PaystubConfig {
    let mut c = reimb_cfg();
    c.distribution.insert("...111".into(), "assets:checking:first".into());
    c.distribution.insert("...222".into(), "assets:checking:main".into());
    c
}

#[test]
fn rippling_deposit_lines_are_read_whatever_runs_into_the_label() {
    for (name, net) in [
        ("paystub_rippling_v1_2025.txt", dec!(7951.00)),   // trace on the next line // made-up amount
        ("paystub_rippling_v1_2026.txt", dec!(2056.01)),   // trace number in the label // made-up amount
        ("paystub_rippling_v2.txt", dec!(1048.75)),        // amount in the label // made-up amount
        ("paystub_rippling_v2_rsu.txt", dec!(1310.00)),
        (REIMB, dec!(1348.75)), // made-up amount
    ] {
        assert_eq!(read(name).distribution, vec![("...999".to_string(), net)], "{name}");
    }
    assert_eq!(read(SPLIT).distribution, vec![
        ("...111".to_string(), dec!(1000.00)),
        ("...222".to_string(), dec!(348.75)), // made-up amount
    ]);
}

#[test]
fn a_rippling_net_split_across_accounts_books_one_leg_each() {
    let b = build_paystub_transaction(&read(SPLIT), &split_cfg(), SPLIT).unwrap();
    balanced(&b.tx);
    assert_eq!(b.net_legs, vec![
        ("assets:checking:first".to_string(), dec!(1000.00)),
        ("assets:checking:main".to_string(), dec!(348.75)), // made-up amount
    ]);
    assert_eq!(on(&b.tx, "assets:checking:first"), dec!(1000.00));
    assert_eq!(on(&b.tx, "assets:checking:main"), dec!(348.75)); // made-up amount
}

#[test]
fn an_unmapped_account_suffix_names_itself_and_the_key() {
    let mut c = split_cfg();
    c.distribution.remove("...222");
    let e = build_paystub_transaction(&read(SPLIT), &c, SPLIT).unwrap_err().to_string();
    assert!(e.contains("...222") && e.contains("[paystub.distribution]"), "{e}");
}

#[test]
fn deposit_lines_that_miss_the_net_are_refused() {
    let text = fixture(SPLIT).replacen("Trace: $348.75", "Trace: $348.76", 1); // made-up amount
    let s = parse_paystub(detect_paystub(&text).unwrap(), &text);
    let e = match s {
        Err(e) => e.to_string(),
        Ok(s) => build_paystub_transaction(&s, &split_cfg(), SPLIT).unwrap_err().to_string(),
    };
    assert!(e.contains("1348.76") || e.contains("1,348.76"), "{e}"); // made-up amount
}

#[test]
fn a_nonzero_advance_is_outside_gross_and_checked_against_the_summary() {
    let text = fixture(REIMB)
        .replacen("Advance (Non-taxable)       $0.00", "Advance (Non-taxable)       $0.02", 1)
        .replacen("0.0000             $0.00              0.0000            $0.00", "0.0000             $0.02              0.0000            $0.02", 1)
        .replace("$1,348.75", "$1,348.77"); // made-up amount
    let s = parse_paystub(detect_paystub(&text).unwrap(), &text).unwrap();
    let adv = s.lines.iter().find(|l| l.label == "Advance (Non-taxable)").unwrap();
    assert_eq!((adv.section, adv.current), (Section::Adjustment, dec!(0.02)));
    assert_eq!(s.current.advances, Some(dec!(0.02)));
    let tx = build_paystub_transaction(&s, &reimb_cfg(), REIMB).unwrap().tx;
    balanced(&tx);
    assert_eq!(on(&tx, "expenses:taxes:payroll:adjustments"), dec!(-0.02));
    assert_eq!(on(&tx, "assets:checking:main"), dec!(1348.77)); // made-up amount

    let bad = text.replacen("Advance (Non-taxable)       $0.02", "Advance (Non-taxable)       $0.03", 1);
    let e = parse_paystub(detect_paystub(&bad).unwrap(), &bad).unwrap_err().to_string();
    assert!(e.contains("advance") && e.contains("0.03"), "{e}");
}

#[test]
fn adp_earnings_statement_ignores_memo_lines() {
    let s = read("paystub_adp.txt");
    assert_eq!(s.layout, PaystubLayout::Adp);
    assert_eq!(s.pay_date, date("2025-08-29"));
    assert_eq!(s.period, Some((date("2025-08-09"), date("2025-08-22"))));
    assert_eq!(s.employer.as_deref(), Some("Example Aerospace Corp."));
    assert_eq!(s.current.net, Some(dec!(1683.60))); // made-up amount
    assert!(!s.lines.iter().any(|l| l.label.contains("PTO") || l.label.contains("Life-Imp") || l.label.contains("ER HSA")));
    assert!(!s.lines.iter().any(|l| l.label.contains("taxable wages")));

    let tx = book("paystub_adp.txt");
    balanced(&tx);
    assert_eq!(on(&tx, "income:salary:sam"), dec!(-4000.00));
    assert_eq!(on(&tx, "assets:hsa"), dec!(300.00));
    assert_eq!(on(&tx, "assets:retirement:401k:roth"), dec!(800.00));
    assert_eq!(on(&tx, "expenses:taxes:payroll:state-leave"), dec!(18.00)); // made-up amount
    assert_eq!(on(&tx, "expenses:insurance:life"), dec!(13.00)); // made-up amount
    assert_eq!(on(&tx, "assets:checking:main"), dec!(1683.60)); // made-up amount
}

// ── importing a stub into a ledger ────────────────────────────────────────

use glean_core::importer::paystub::ledger::DepositStatus;
use glean_core::store::GleanStore;
use std::fs;
use std::path::PathBuf;

const TOML: &str = r#"[tithing]
base_accounts = ["income:salary"]
exclude_accounts = []
rate = 0.10

[sync]
journal_dir = "."
cache_path = ":memory:"

[import.accounts]
"chase-checking" = "assets:checking:main"

[paystub]
person = "sam"
deposit_account = "assets:checking:main"

[paystub.distribution]
"First Example" = "assets:checking:first"
"Example Trust" = "assets:checking:main"
"...111" = "assets:checking:first"
"...222" = "assets:checking:main"
"#;

/// The bank's own export: the stub's net arriving three days after the pay
/// date (so in a different month journal, and outside the ±1-day statement
/// dedup window), and a coffee.
const BANK_CSV: &str = concat!(
    "Details,Posting Date,Description,Amount,Type,Balance,Check or Slip #\n",
    "CREDIT,03/02/2026,EXAMPLE ROBOTICS PAYROLL,2056.01,ACH_CREDIT,2056.01,\n", // made-up amount
    "DEBIT,03/03/2026,CORNER COFFEE,-4.50,DEBIT_CARD,2051.51,\n", // made-up amount
);

struct Ledger {
    tmp: tempfile::TempDir,
}

impl Ledger {
    fn new() -> Self {
        let tmp = tempfile::tempdir().unwrap();
        fs::create_dir_all(tmp.path().join("data")).unwrap();
        fs::create_dir_all(tmp.path().join("inbox")).unwrap();
        fs::write(tmp.path().join("data/glean.toml"), TOML).unwrap();
        Self { tmp }
    }
    fn data(&self) -> PathBuf { self.tmp.path().join("data") }
    fn inbox(&self, name: &str, body: &str) -> PathBuf {
        let p = self.tmp.path().join("inbox").join(name);
        fs::write(&p, body).unwrap();
        p
    }
    fn journal(&self, rel: &str, body: &str) {
        let p = self.data().join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, body).unwrap();
    }
    fn store(&self) -> GleanStore { GleanStore::from_dir(&self.data()).unwrap() }
    /// Every journal under the data dir, by relative path.
    fn journals(&self) -> std::collections::BTreeMap<String, String> {
        let mut out = std::collections::BTreeMap::new();
        for e in walkdir::WalkDir::new(self.data()).into_iter().flatten() {
            let p = e.path();
            if p.extension().is_some_and(|x| x == "journal") {
                out.insert(p.strip_prefix(self.data()).unwrap().to_string_lossy().to_string(), fs::read_to_string(p).unwrap());
            }
        }
        out
    }
    /// Preview the stub fixture `name` as if it were the PDF `stub.pdf`.
    fn preview_stub(&self, store: &GleanStore, name: &str) -> glean_core::store::ImportPreview {
        self.preview_stub_text(store, &fixture(name))
    }
    fn preview_stub_text(&self, store: &GleanStore, text: &str) -> glean_core::store::ImportPreview {
        let pdf = self.inbox("stub.pdf", text);
        store.import_preview_pdf_text(text, &pdf).unwrap()
    }
    fn import_bank(&self, store: &mut GleanStore) -> usize {
        let csv = self.inbox("bank.csv", BANK_CSV);
        let p = store.import_preview(&csv).unwrap();
        let n = p.new_transactions.len();
        if n > 0 { store.import_commit(&p).unwrap(); }
        n
    }
}

fn balance(store: &GleanStore, acct: &str) -> Decimal {
    store.account_balances().unwrap().into_iter().find(|(a, _)| a == acct).map(|(_, v)| v).unwrap_or_default()
}

fn payees(store: &GleanStore) -> Vec<String> {
    store.export_transactions(None, None).unwrap().into_iter().map(|t| t.payee).collect()
}

#[test]
fn a_stub_replaces_the_banks_deposit_and_cash_still_reconciles() {
    let l = Ledger::new();
    let mut store = l.store();
    assert_eq!(l.import_bank(&mut store), 2);
    let cash_before = balance(&store, "assets:checking:main");
    assert_eq!(cash_before, dec!(2051.51)); // made-up amount

    let preview = l.preview_stub(&store, "paystub_rippling_v1_2026.txt");
    assert_eq!(preview.new_transactions.len(), 1, "the deposit is not a duplicate of the stub");
    let stub = preview.paystub.as_ref().unwrap();
    assert_eq!(stub.net, dec!(2056.01)); // made-up amount
    assert!(matches!(&stub.deposits[0].deposit, DepositStatus::Matched { payee, .. } if payee == "EXAMPLE ROBOTICS PAYROLL"), "{:?}", stub.deposits);

    let result = store.import_commit(&preview).unwrap();
    assert_eq!((result.imported_count, result.deposits_voided), (1, 1));

    // Cash is unchanged — the split's net leg took the deposit's place — and
    // income is now gross, not net.
    assert_eq!(balance(&store, "assets:checking:main"), cash_before);
    assert_eq!(balance(&store, "income:salary:sam"), dec!(-4000.00));
    assert_eq!(balance(&store, "assets:retirement:401k:roth"), dec!(400.00));
    assert!(!payees(&store).contains(&"EXAMPLE ROBOTICS PAYROLL".to_string()));
    // The void sits in the deposit's own (March) journal and names the stub.
    let march = &l.journals()["2026/03-march.journal"];
    let id = preview.new_transactions[0].id;
    assert!(march.contains(&format!("covered by paystub {id} (import batch {})", result.batch_id.clone().unwrap())), "{march}");
    assert!(l.journals()["2026/02-february.journal"].contains("Paycheck — EXAMPLE ROBOTICS INC"));
}

#[test]
fn reimporting_the_bank_statement_after_the_void_adds_nothing() {
    let l = Ledger::new();
    let mut store = l.store();
    l.import_bank(&mut store);
    let p = l.preview_stub(&store, "paystub_rippling_v1_2026.txt");
    store.import_commit(&p).unwrap();

    let again = store.import_preview(&l.inbox("bank.csv", BANK_CSV)).unwrap();
    assert_eq!(again.new_transactions.len(), 0, "{:?}", again.new_transactions);
    // The deposit is three days from the pay date — inside the stub's match
    // window — so the stub's own net leg absorbs it (the voided entry would
    // too); either way it is the paycheck, and only once.
    assert!(again.duplicates.iter().any(|d| !d.voided && d.existing_payee.starts_with("Paycheck")), "{:?}", again.duplicates);
    assert_eq!(again.duplicates.len(), 2, "the deposit and the coffee");
}

#[test]
fn reimporting_the_same_stub_is_a_duplicate() {
    let l = Ledger::new();
    let mut store = l.store();
    l.import_bank(&mut store);
    let p = l.preview_stub(&store, "paystub_rippling_v1_2026.txt");
    store.import_commit(&p).unwrap();

    let again = l.preview_stub(&store, "paystub_rippling_v1_2026.txt");
    assert_eq!((again.new_transactions.len(), again.duplicates.len()), (0, 1));
    assert!(again.paystub.as_ref().unwrap().deposits.is_empty(), "nothing to void for a stub already booked");
    let r = store.import_commit(&again).unwrap();
    assert_eq!((r.imported_count, r.deposits_voided), (0, 0));
}

#[test]
fn glean_undo_takes_back_the_split_and_restores_the_deposit() {
    let l = Ledger::new();
    let mut store = l.store();
    l.import_bank(&mut store);
    let before = l.journals();
    let p = l.preview_stub(&store, "paystub_rippling_v1_2026.txt");
    store.import_commit(&p).unwrap();
    assert_ne!(l.journals(), before);

    store.undo(None).unwrap();
    // `glean undo` restores the files byte for byte, whatever the months.
    let after: std::collections::BTreeMap<_, _> = l.journals().into_iter().filter(|(_, t)| !t.is_empty()).collect();
    assert_eq!(after, before);
    assert!(payees(&store).contains(&"EXAMPLE ROBOTICS PAYROLL".to_string()));
    assert_eq!(balance(&store, "income:salary:sam"), dec!(0));
}

#[test]
fn undoing_the_batch_later_restores_the_deposit_too() {
    let l = Ledger::new();
    let mut store = l.store();
    l.import_bank(&mut store);
    let p = l.preview_stub(&store, "paystub_rippling_v1_2026.txt");
    let batch = store.import_commit(&p).unwrap().batch_id.unwrap();
    // Something newer on top, so the batch is not the latest change.
    let coffee = store.export_transactions(None, None).unwrap().into_iter().find(|t| t.payee == "CORNER COFFEE").unwrap();
    store.add_tags(coffee.id, &["kind:treat".to_string()]).unwrap();

    let r = store.undo_import_batch(&batch).unwrap();
    assert_eq!((r.tx_removed, r.deposits_restored), (1, 1));
    assert!(payees(&store).contains(&"EXAMPLE ROBOTICS PAYROLL".to_string()));
    assert!(!payees(&store).iter().any(|p| p.starts_with("Paycheck")));
    assert!(!l.journals().values().any(|t| t.contains("glean-void")), "{:?}", l.journals());
    assert_eq!(balance(&store, "assets:checking:main"), dec!(2051.51)); // made-up amount

    // And the stub imports as new again, finding its deposit again.
    let again = l.preview_stub(&store, "paystub_rippling_v1_2026.txt");
    assert_eq!(again.new_transactions.len(), 1);
    assert!(matches!(again.paystub.unwrap().deposits[0].deposit, DepositStatus::Matched { .. }));
}

#[test]
fn no_matching_deposit_still_imports_and_says_so() {
    let l = Ledger::new();
    let mut store = l.store();
    let p = l.preview_stub(&store, "paystub_rippling_v1_2026.txt");
    assert_eq!(p.paystub.as_ref().unwrap().deposits[0].deposit, DepositStatus::NotFound);
    let r = store.import_commit(&p).unwrap();
    assert_eq!((r.imported_count, r.deposits_voided), (1, 0));
    assert_eq!(balance(&store, "assets:checking:main"), dec!(2056.01)); // made-up amount
}

const TWO_DEPOSITS: &str = "\
2026-02-26 * EXAMPLE ROBOTICS PAYROLL
    ; glean-id: 10000000-0000-4000-8000-000000000001
    assets:checking:main                         $2056.01  ; made-up amount
    income:salary:sam                            -$2056.01  ; made-up amount

2026-02-28 * EXAMPLE ROBOTICS PAYROLL
    ; glean-id: 10000000-0000-4000-8000-000000000002
    assets:checking:main                         $2056.01  ; made-up amount
    income:salary:sam                            -$2056.01  ; made-up amount
";

#[test]
fn two_candidate_deposits_are_ambiguous_and_neither_is_voided() {
    let l = Ledger::new();
    l.journal("2026/02-february.journal", TWO_DEPOSITS);
    let mut store = l.store();
    let p = l.preview_stub(&store, "paystub_rippling_v1_2026.txt");
    assert_eq!(p.paystub.as_ref().unwrap().deposits[0].deposit, DepositStatus::Ambiguous { count: 2 });
    let r = store.import_commit(&p).unwrap();
    assert_eq!((r.imported_count, r.deposits_voided), (1, 0));
    assert!(!l.journals()["2026/02-february.journal"].contains("glean-void"));
}

#[test]
fn a_reviewed_deposit_is_voided_and_one_without_an_id_is_left_alone() {
    // Reviewed and hand-categorized: the stub still supersedes it.
    let l = Ledger::new();
    l.journal("2026/02-february.journal", &TWO_DEPOSITS[..TWO_DEPOSITS.find("\n\n").unwrap() + 1].replace("2026-02-26", "2026-02-27"));
    let mut store = l.store();
    let p = l.preview_stub(&store, "paystub_rippling_v1_2026.txt");
    assert_eq!(store.import_commit(&p).unwrap().deposits_voided, 1);
    assert_eq!(balance(&store, "income:salary:sam"), dec!(-4000.00));

    // A hand-written deposit with no glean-id cannot be voided safely.
    let l = Ledger::new();
    l.journal("2026/02-february.journal", "2026-02-27 * Payroll\n    assets:checking:main  $2056.01\n    income:salary:sam  -$2056.01\n"); // made-up amount
    let mut store = l.store();
    let p = l.preview_stub(&store, "paystub_rippling_v1_2026.txt");
    assert!(matches!(p.paystub.as_ref().unwrap().deposits[0].deposit, DepositStatus::NoId { .. }));
    assert_eq!(store.import_commit(&p).unwrap().deposits_voided, 0);
}

#[test]
fn a_net_split_across_banks_voids_each_banks_deposit() {
    let l = Ledger::new();
    l.journal("2026/08-august.journal", "\
2026-08-14 ! DIRECT DEP FIRST EXAMPLE
    ; glean-id: 10000000-0000-4000-8000-000000000011
    assets:checking:first                        $1000.00
    income:uncategorized                         -$1000.00

2026-08-15 ! DIRECT DEP EXAMPLE TRUST
    ; glean-id: 10000000-0000-4000-8000-000000000012
    assets:checking:main                         $348.75  ; made-up amount
    income:uncategorized                         -$348.75  ; made-up amount
");
    fs::write(l.data().join("glean.toml"), TOML.replace("[paystub]\n", "[paystub]\nreimbursement_account = \"income:reimbursement\"\n")).unwrap();
    let mut store = l.store();
    let p = l.preview_stub(&store, "paystub_rippling_v2_split.txt");
    let deps = &p.paystub.as_ref().unwrap().deposits;
    assert_eq!(deps.len(), 2);
    assert!(deps.iter().all(|d| matches!(d.deposit, DepositStatus::Matched { .. })), "{deps:?}");
    assert_eq!(store.import_commit(&p).unwrap().deposits_voided, 2);
    assert_eq!(balance(&store, "assets:checking:first"), dec!(1000.00));
    assert_eq!(balance(&store, "assets:checking:main"), dec!(348.75)); // made-up amount
    assert_eq!(balance(&store, "income:uncategorized"), dec!(0));
}

#[test]
fn an_unknown_line_stops_the_preview_naming_it() {
    let l = Ledger::new();
    let store = l.store();
    let text = fixture("paystub_rippling_v1_2026.txt").replace("Legal Aid", "Pet Plan ");
    let pdf = l.inbox("stub.pdf", &text);
    let e = store.import_preview_pdf_text(&text, &pdf).unwrap_err().to_string();
    assert!(e.contains("Pet Plan") && e.contains("[paystub.accounts]"), "{e}");
}

#[test]
fn a_stub_without_a_deposit_account_asks_for_one() {
    let l = Ledger::new();
    fs::write(l.data().join("glean.toml"), TOML.split("[paystub]").next().unwrap()).unwrap();
    let store = l.store();
    let text = fixture("paystub_adp.txt");
    let e = store.import_preview_pdf_text(&text, &l.inbox("stub.pdf", &text)).unwrap_err().to_string();
    assert!(e.contains("deposit_account"), "{e}");
}

#[test]
fn a_bad_paystub_config_is_refused_at_load() {
    let l = Ledger::new();
    fs::write(l.data().join("glean.toml"), TOML.replace("assets:checking:main\"\n\n[paystub.distribution]", "assets:my checking\"\n\n[paystub.distribution]")).unwrap();
    assert!(GleanStore::from_dir(&l.data()).is_err());
}


// ── the same stub twice in one folder (glean-go oct-2026c, "Rust bugs" 2) ──
//
// Both stubs were previewed against the ledger before either was booked, so
// both matched the one bank deposit; the commit wrote the second split too,
// its void then failed, and the batch line counted one paycheck while the
// journal held two — income counted twice.

fn paychecks(l: &Ledger) -> usize {
    l.journals().values().map(|t| t.matches("Paycheck — ").count()).sum()
}

#[test]
fn the_same_stub_twice_in_one_batch_books_one_paycheck() {
    let l = Ledger::new();
    let mut store = l.store();
    l.import_bank(&mut store);
    let text = fixture("paystub_rippling_v1_2026.txt");
    let a = store.import_preview_pdf_text(&text, &l.inbox("a.pdf", &text)).unwrap();
    let b = store.import_preview_pdf_text(&text, &l.inbox("b.pdf", &text)).unwrap();
    assert_eq!(b.new_transactions.len(), 1, "previewed alone, the copy looks new");

    let out = store.import_commit_many(&[a, b]).unwrap();
    assert!(out.iter().all(|o| o.error.is_none()), "{:?}", out.iter().map(|o| o.error.as_ref().map(|e| e.to_string())).collect::<Vec<_>>());
    assert_eq!((out[0].result.imported_count, out[0].result.deposits_voided), (1, 1));
    assert_eq!((out[1].result.imported_count, out[1].result.duplicate_count, out[1].result.deposits_voided), (0, 1, 0),
        "the copy is a duplicate of the stub the batch just booked");
    assert_eq!(paychecks(&l), 1);
    assert_eq!(balance(&store, "income:salary:sam"), dec!(-4000.00), "income counted once");
    assert_eq!(balance(&store, "assets:checking:main"), dec!(2051.51)); // made-up amount
}

#[test]
fn a_stub_whose_deposit_void_fails_is_still_counted() {
    // Two different stubs (a day apart) both claim the one deposit. The first
    // voids it; the second is booked but has nothing left to void. That is a
    // failure to report — and the paycheck it wrote must be in the count.
    let l = Ledger::new();
    let mut store = l.store();
    l.import_bank(&mut store);
    let text = fixture("paystub_rippling_v1_2026.txt");
    let later = text.replacen("02/27/2026", "02/28/2026", 1);
    let a = store.import_preview_pdf_text(&text, &l.inbox("a.pdf", &text)).unwrap();
    let b = store.import_preview_pdf_text(&later, &l.inbox("b.pdf", &later)).unwrap();
    assert!(matches!(b.paystub.as_ref().unwrap().deposits[0].deposit, DepositStatus::Matched { .. }));

    let out = store.import_commit_many(&[a, b]).unwrap();
    assert!(out[0].error.is_none());
    assert!(out[1].error.is_some(), "the failed void is reported");
    assert_eq!(paychecks(&l), 2);
    assert_eq!(out.iter().map(|o| o.result.imported_count).sum::<usize>(), 2,
        "every paycheck written is counted");
}

#[test]
fn a_booked_reimbursement_keeps_its_label_through_the_journal() {
    let l = Ledger::new();
    fs::write(l.data().join("glean.toml"), TOML.replace(
        "deposit_account = \"assets:checking:main\"\n",
        "deposit_account = \"assets:checking:main\"\nreimbursement_account = \"expenses:benefits:reimbursed\"\n",
    )).unwrap();
    let mut store = l.store();
    let p = l.preview_stub(&store, REIMB);
    store.import_commit(&p).unwrap();
    let aug = &l.journals()["2026/08-august.journal"];
    assert!(aug.lines().any(|x| x.contains("expenses:benefits:reimbursed") && x.ends_with("; Benefits Reimbursement")), "{aug}");
    assert_eq!(balance(&store, "expenses:benefits:reimbursed"), dec!(-300.00));
    assert_eq!(balance(&store, "assets:checking:main"), dec!(1348.75)); // made-up amount
    let tx = store.export_transactions(None, None).unwrap().into_iter().find(|t| t.payee.starts_with("Paycheck")).unwrap();
    let posting = tx.postings.iter().find(|p| p.account == "expenses:benefits:reimbursed").unwrap();
    assert_eq!(posting.tags, vec!["Benefits Reimbursement".to_string()]);
}

// ── the stub before the bank statement ────────────────────────────────────
//
// The stub's net leg already books the deposit. When the statement comes in
// later, its deposit of that net — anywhere in the window the stub would have
// searched — is the stub's money, not new money.

#[test]
fn a_bank_statement_imported_after_its_stub_does_not_book_the_deposit_again() {
    let l = Ledger::new();
    let mut store = l.store();
    let p = l.preview_stub(&store, "paystub_rippling_v1_2026.txt");
    assert_eq!(store.import_commit(&p).unwrap().deposits_voided, 0, "no deposit yet");

    // The deposit sits three days after the pay date.
    let bank = store.import_preview(&l.inbox("bank.csv", BANK_CSV)).unwrap();
    assert_eq!(bank.new_transactions.len(), 1, "only the coffee is new: {:?}", bank.new_transactions);
    assert!(bank.duplicates.iter().any(|d| !d.voided && d.existing_payee.starts_with("Paycheck")), "{:?}", bank.duplicates);
    store.import_commit(&bank).unwrap();
    assert_eq!(balance(&store, "assets:checking:main"), dec!(2051.51), "cash counts the paycheck once"); // made-up amount
    assert_eq!(balance(&store, "income:salary:sam"), dec!(-4000.00));
    assert!(!payees(&store).contains(&"EXAMPLE ROBOTICS PAYROLL".to_string()));
}

#[test]
fn a_deposit_outside_the_window_after_its_stub_is_still_new() {
    let l = Ledger::new();
    let mut store = l.store();
    let p = l.preview_stub(&store, "paystub_rippling_v1_2026.txt");
    store.import_commit(&p).unwrap();
    // Four days out, past match_window_days = 3: not the stub's deposit.
    let late = BANK_CSV.replace("03/02/2026", "03/03/2026");
    let bank = store.import_preview(&l.inbox("bank.csv", &late)).unwrap();
    assert_eq!(bank.new_transactions.len(), 2, "{:?}", bank.duplicates);
}

#[test]
fn a_stub_and_its_bank_statement_in_one_batch_book_the_deposit_once() {
    let l = Ledger::new();
    let mut store = l.store();
    let text = fixture("paystub_rippling_v1_2026.txt");
    let stub = store.import_preview_pdf_text(&text, &l.inbox("stub.pdf", &text)).unwrap();
    let bank = store.import_preview(&l.inbox("bank.csv", BANK_CSV)).unwrap();
    assert_eq!(bank.new_transactions.len(), 2, "previewed alone, the deposit looks new");
    let out = store.import_commit_many(&[stub, bank]).unwrap();
    assert!(out.iter().all(|o| o.error.is_none()));
    assert_eq!(out[1].result.imported_count, 1, "the deposit is the stub's money");
    assert_eq!(balance(&store, "assets:checking:main"), dec!(2051.51)); // made-up amount
}

// ── a Rippling net split across two accounts, either order ────────────────

const SPLIT_DEPOSITS: &str = "\
2026-08-14 * EXAMPLE ROBOTICS PAYROLL
    ; glean-id: 10000000-0000-4000-8000-000000000021
    assets:checking:first                        $1000.00
    income:uncategorized                         -$1000.00

2026-08-17 * EXAMPLE ROBOTICS PAYROLL
    ; glean-id: 10000000-0000-4000-8000-000000000022
    assets:checking:main                         $348.75  ; made-up amount
    income:uncategorized                         -$348.75  ; made-up amount
";

fn split_ledger() -> Ledger {
    let l = Ledger::new();
    fs::write(l.data().join("glean.toml"), TOML.replace(
        "deposit_account = \"assets:checking:main\"\n",
        "deposit_account = \"assets:checking:main\"\nreimbursement_account = \"expenses:benefits:reimbursed\"\n",
    )).unwrap();
    l
}

#[test]
fn a_split_stub_after_its_statements_voids_each_deposit() {
    let l = split_ledger();
    l.journal("2026/08-august.journal", SPLIT_DEPOSITS);
    let mut store = l.store();
    let p = l.preview_stub(&store, SPLIT);
    let deps = &p.paystub.as_ref().unwrap().deposits;
    assert!(deps.iter().all(|d| matches!(d.deposit, DepositStatus::Matched { .. })), "{deps:?}");
    assert_eq!(store.import_commit(&p).unwrap().deposits_voided, 2);
    assert_eq!(balance(&store, "assets:checking:first"), dec!(1000.00));
    assert_eq!(balance(&store, "assets:checking:main"), dec!(348.75)); // made-up amount
    assert_eq!(balance(&store, "income:uncategorized"), dec!(0));
}

#[test]
fn a_split_stub_before_its_statements_absorbs_each_deposit() {
    use glean_core::models::transaction::Posting;
    let l = split_ledger();
    let mut store = l.store();
    let p = l.preview_stub(&store, SPLIT);
    store.import_commit(&p).unwrap();
    // Each bank's own deposit, as its statement would bring it in, up to the
    // match window away from the pay date.
    for (acct, amount, day) in [("assets:checking:first", dec!(1000.00), "2026-08-14"), ("assets:checking:main", dec!(348.75), "2026-08-17")] { // made-up amount
        let mut tx = p.new_transactions[0].clone();
        tx.id = uuid::Uuid::new_v4();
        tx.date = day.parse().unwrap();
        tx.import_source = Some("chase".into());
        tx.postings = vec![
            Posting { account: acct.into(), amount, currency: "USD".into(), tags: vec![], balance_assertion: None },
            Posting { account: "income:uncategorized".into(), amount: -amount, currency: "USD".into(), tags: vec![], balance_assertion: None },
        ];
        let d = store.find_import_duplicates(&[tx], acct).unwrap();
        assert_eq!(d.len(), 1, "{acct}: the stub's leg already books this deposit");
        assert!(d[0].existing_payee.starts_with("Paycheck"));
    }
}
