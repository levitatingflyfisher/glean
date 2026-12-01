//! Envelopes and To Be Budgeted fund from pay as booked. A paycheck booked
//! gross (income −5,600; taxes, a 401k, take-home to checking) funds the
//! budget with the gross, and its taxes and pre-tax deductions fill and
//! spend themselves as envelopes — so what is left to budget is the
//! take-home, exactly as for a household that books only the net deposit.

use glean_core::store::GleanStore;
use rust_decimal_macros::dec;
use tempfile::TempDir;

const TOML: &str = "[sync]\njournal_dir = \".\"\n\n[[envelope]]\nname = \"Groceries\"\naccounts = [\"expenses:food\"]\ndefault_monthly = \"1000.00\"\nrollover = false\n";

const ACCOUNTS: &str = "\
account assets:checking
account assets:retirement:401k
    ; glean-is-budgeted: false
account expenses:taxes
    ; glean-is-budgeted: false
account expenses:taxes:federal
    ; glean-is-budgeted: false
account expenses:taxes:state
    ; glean-is-budgeted: false
";

const GROSS: &str = "\
2026-03-15 * Payroll
    ; glean-id: 10000000-0000-4000-8000-000000000001
    assets:checking  $4560.00
    expenses:taxes:federal  $600.00
    expenses:taxes:state  $140.00
    assets:retirement:401k  $300.00
    income:salary  -$5600.00

2026-03-20 * Market
    ; glean-id: 10000000-0000-4000-8000-000000000002
    expenses:food  $1200.00
    assets:checking  -$1200.00
";

const NET: &str = "\
2026-03-15 * Payroll
    ; glean-id: 10000000-0000-4000-8000-000000000001
    assets:checking  $4560.00
    income:salary  -$4560.00

2026-03-20 * Market
    ; glean-id: 10000000-0000-4000-8000-000000000002
    expenses:food  $1200.00
    assets:checking  -$1200.00
";

fn store(journal: &str) -> (TempDir, GleanStore) {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("glean.toml"), TOML).unwrap();
    std::fs::write(dir.path().join("accounts.journal"), ACCOUNTS).unwrap();
    std::fs::write(dir.path().join("2026.journal"), journal).unwrap();
    let s = GleanStore::from_dir(dir.path()).unwrap();
    (dir, s)
}

#[test]
fn a_gross_paystub_and_a_net_deposit_leave_the_same_amount_to_budget() {
    let (_g, gross) = store(GROSS);
    let (_n, net) = store(NET);
    let g = gross.get_to_be_budgeted("2026-03").unwrap();
    let n = net.get_to_be_budgeted("2026-03").unwrap();
    assert_eq!(g.available, n.available);
    assert_eq!(g.available, dec!(3560.00));
    // Funded from income as booked: the gross, with what pay withheld
    // filling its own envelopes off the top.
    assert_eq!((g.income, g.withheld, g.allocated), (dec!(5600.00), dec!(1040.00), dec!(1000.00)));
    // A household booking only the net deposit sees nothing new.
    assert_eq!((n.income, n.withheld), (dec!(4560.00), dec!(0)));
}

#[test]
fn the_tax_envelopes_show_their_amounts_and_are_never_overspent() {
    let (_g, gross) = store(GROSS);
    let envs = gross.get_pay_envelopes(2026, 3).unwrap();
    let got: Vec<(&str, _, _, _)> = envs.iter().map(|e| (e.accounts[0].as_str(), e.allocated, e.spent, e.available)).collect();
    assert_eq!(
        got,
        vec![
            ("assets:retirement:401k", dec!(300.00), dec!(300.00), dec!(0)),
            ("expenses:taxes:federal", dec!(600.00), dec!(600.00), dec!(0)),
            ("expenses:taxes:state", dec!(140.00), dec!(140.00), dec!(0)),
        ]
    );
    assert!(envs.iter().all(|e| e.auto && !e.is_overspent()));
    // The household's own envelopes are untouched and say they are theirs.
    let own = gross.get_envelope_status(2026, 3).unwrap();
    assert_eq!(own.len(), 1);
    assert!(!own[0].auto);
    assert_eq!(own[0].spent, dec!(1200.00));

    let (_n, net) = store(NET);
    assert!(net.get_pay_envelopes(2026, 3).unwrap().is_empty());
}

#[test]
fn dividends_reinvested_inside_a_brokerage_are_not_pay() {
    // Income with no on-budget leg never reached the budget: nothing withheld.
    let (_d, s) = store(&format!(
        "{NET}\n2026-03-28 * Dividend\n    ; glean-id: 10000000-0000-4000-8000-000000000003\n    assets:retirement:401k  $50.00\n    income:dividends  -$50.00\n"
    ));
    assert!(s.get_pay_envelopes(2026, 3).unwrap().is_empty());
    assert_eq!(s.get_to_be_budgeted("2026-03").unwrap().available, dec!(3560.00));
}
