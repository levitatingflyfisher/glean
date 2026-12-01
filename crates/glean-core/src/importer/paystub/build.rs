//! A [`Paystub`] → one balanced split [`Transaction`].
//!
//! Every booked line becomes a posting; lines landing on the same account are
//! summed into one (salary + bonus, medical + dental + vision). The postings
//! that carry the net to the bank are what the importer later matches against
//! the bank's own deposit.
//!
//! **Reconcile, never fudge.** The booked lines must add up to the net the
//! stub prints, to the cent: gross − imputed − deductions − taxes ± printed
//! corrections = net. When they do not, the stub is refused with the
//! difference — there is no plug posting that would quietly absorb a misread.

use super::{
    classify::{booking_for, Booking, Kind},
    classify::classify,
    Paystub, Section,
};
use crate::{
    error::{GleanError, Result},
    models::{
        config::PaystubConfig,
        transaction::{Posting, Transaction},
    },
};
use rust_decimal::Decimal;
use uuid::Uuid;

/// The booked transaction and the legs that carry net pay to the bank.
#[derive(Debug, Clone)]
pub struct BuiltPaystub {
    pub tx: Transaction,
    /// (account, amount) — one per bank the net was paid into.
    pub net_legs: Vec<(String, Decimal)>,
}

fn err(stub: &Paystub, msg: impl std::fmt::Display) -> GleanError {
    GleanError::ValidationError(format!("paystub dated {}: {msg}", stub.pay_date))
}

/// The refusal for a stub whose lines do not add up to its net pay, naming
/// what was printed but not counted — the usual cause is a row the layout
/// newly prints — and flagging any row the exact size of the gap.
fn mismatch_message(stub: &Paystub, booked: Decimal, net: Decimal, skipped: &[(String, Decimal)]) -> String {
    let gap = booked - net;
    let fits = |amt: &Decimal| amt.abs() == gap.abs();
    let named = |(label, amt): &(String, Decimal)| {
        let mark = if fits(amt) { " (the size of the gap)" } else { "" };
        format!("\"{label}\" {amt}{mark}")
    };
    let mut rows: Vec<String> = stub.unread.iter().map(named).collect();
    rows.extend(skipped.iter().filter(|(_, a)| fits(a)).map(named));
    let mut msg = format!(
        "the lines do not add up to the net pay: they come to {booked}, the stub says {net} \
         (off by {gap}). Nothing was imported."
    );
    if !rows.is_empty() {
        msg.push_str(&format!(" Printed but not counted: {}.", rows.join("; ")));
    }
    msg.push_str(" glean's reader for this layout needs to learn the missing line before this stub can be imported.");
    msg
}

/// Book `stub`. `source_file` is recorded as the import file, like any
/// statement.
pub fn build_paystub_transaction(
    stub: &Paystub,
    cfg: &PaystubConfig,
    source_file: &str,
) -> Result<BuiltPaystub> {
    let deposit = cfg.deposit_account.clone().ok_or_else(|| {
        GleanError::ConfigError(
            "paystub import needs to know where net pay lands: set deposit_account under \
             [paystub] in glean.toml (e.g. deposit_account = \"assets:checking\")"
                .to_string(),
        )
    })?;
    let net = stub.net()?;

    // Lines that move money. A $0.00 line moves nothing and is skipped before
    // it is read at all — a stub prints dozens (employer-paid plans, YTD-only
    // rows), and an unknown label is only worth stopping the import for when
    // it carries money.
    let live: Vec<_> = stub.lines.iter().filter(|l| !l.current.is_zero()).collect();

    // RSU-only: the only pay on the stub is RSU income (an RSU vest's own
    // run), so its taxes are the RSU's taxes.
    let pay_kinds: Vec<Option<Kind>> = live.iter()
        .filter(|l| l.section == Section::Earning)
        .map(|l| classify(l.section, &l.label))
        .filter(|k| *k != Some(Kind::Imputed) && *k != Some(Kind::Adjustment))
        .collect();
    let rsu_only = !pay_kinds.is_empty() && pay_kinds.iter().all(|k| *k == Some(Kind::Rsu));

    // (account, amount, comment labels): lines on one account sum into one
    // posting, which keeps every label it was given.
    let mut postings: Vec<(String, Decimal, Vec<String>)> = Vec::new();
    let mut add = |acct: String, amt: Decimal, label: Option<&str>| {
        let i = match postings.iter().position(|(a, _, _)| *a == acct) {
            Some(i) => { postings[i].1 += amt; i }
            None => { postings.push((acct, amt, vec![])); postings.len() - 1 }
        };
        if let Some(l) = label.map(comment_label).filter(|l| !l.is_empty()) {
            if !postings[i].2.contains(&l) { postings[i].2.push(l); }
        }
    };
    let mut booked_net = Decimal::ZERO;
    // Lines read but deliberately not booked (imputed pay): suspects only
    // when one is the exact size of a gap.
    let mut skipped: Vec<(String, Decimal)> = Vec::new();
    for line in &live {
        // What this line does to the net: pay adds, taxes and deductions take
        // away, a printed correction carries its own sign.
        let effect = match line.section {
            Section::Earning | Section::Reimbursement => line.current,
            Section::Tax | Section::Deduction => -line.current,
            Section::Adjustment => line.current,
            Section::EmployerBenefit => Decimal::ZERO,
        };
        match booking_for(line.section, &line.label, rsu_only, cfg).map_err(|m| err(stub, m))? {
            Booking::Skip => skipped.push((line.label.clone(), line.current)),
            Booking::Account(acct) => {
                if line.section == Section::EmployerBenefit {
                    // Only an employer HSA contribution is booked from this
                    // section; any other mapped line here is informational.
                    return Err(err(stub, format!(
                        "{:?} is an employer benefit line; only an employer HSA \
                         contribution can be booked from it", line.label
                    )));
                }
                // A reimbursement's account is the household's own choice,
                // often shared with other money; the label says what it was.
                let label = (line.section == Section::Reimbursement).then_some(line.label.as_str());
                add(acct, -effect, label);
                booked_net += effect;
            }
            Booking::EmployerHsa { asset, income } => {
                add(asset, line.current, None);
                add(income, -line.current, None);
            }
        }
    }

    if booked_net != net {
        return Err(err(stub, mismatch_message(stub, booked_net, net, &skipped)));
    }

    // Where the net went.
    let net_legs = net_destinations(stub, net, &deposit, cfg)?;
    for (acct, amt) in &net_legs {
        add(acct.clone(), *amt, None);
    }

    let postings: Vec<Posting> = postings.into_iter()
        .filter(|(_, a, _)| !a.is_zero())
        .map(|(account, amount, tags)| Posting {
            account,
            amount,
            currency: "USD".into(),
            tags,
            balance_assertion: None,
        })
        .collect();
    debug_assert_eq!(postings.iter().map(|p| p.amount).sum::<Decimal>(), Decimal::ZERO);

    let payee = match &stub.employer {
        Some(e) => format!("Paycheck — {e}"),
        None => format!("Paycheck ({})", stub.layout.display_name()),
    };
    let notes = stub.period.map(|(a, b)| format!("pay period {a} to {b}"));
    let tx = Transaction {
        id:               Uuid::new_v4(),
        date:             stub.pay_date,
        payee,
        description:      None,
        reviewed:         false,
        reviewed_by:      None,
        transfer_pair:    None,
        reimburses:       None,
        import_source:    Some(stub.layout.import_source().to_string()),
        import_file:      Some(source_file.to_string()),
        import_line:      Some(1),
        import_batch:     None,
        auto_categorized: false,
        notes,
        journal_file:     String::new(),
        journal_line:     0,
        postings,
    };
    Ok(BuiltPaystub { tx, net_legs })
}

/// A printed label as a posting comment. The writer emits posting tags after
/// `; `, joined by `, `, and the parser splits them back on commas and reads
/// `name:value` as a tag — so a label must carry none of `,` `;` `:` or a
/// control character, and statement text never reaches the journal raw.
fn comment_label(label: &str) -> String {
    label.chars()
        .map(|c| if c == ',' || c == ';' || c == ':' || c.is_control() { ' ' } else { c })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// The net's legs: one per bank the stub's "Distribution of Net Payment"
/// names, or the whole net to `deposit` when it names none or just one.
fn net_destinations(
    stub: &Paystub,
    net: Decimal,
    deposit: &str,
    cfg: &PaystubConfig,
) -> Result<Vec<(String, Decimal)>> {
    if stub.distribution.len() <= 1 {
        if let Some((bank, amt)) = stub.distribution.first() {
            if *amt != net {
                return Err(err(stub, format!(
                    "the deposit to {bank:?} ({amt}) is not the net pay ({net})"
                )));
            }
            return Ok(vec![(bank_account(bank, cfg).unwrap_or_else(|| deposit.to_string()), net)]);
        }
        return Ok(vec![(deposit.to_string(), net)]);
    }
    let total: Decimal = stub.distribution.iter().map(|(_, a)| *a).sum();
    if total != net {
        return Err(err(stub, format!(
            "the net pay was split across banks totalling {total}, but the net is {net}"
        )));
    }
    let mut legs: Vec<(String, Decimal)> = Vec::new();
    for (bank, amt) in &stub.distribution {
        let acct = bank_account(bank, cfg).ok_or_else(|| err(stub, match suffix_digits(bank) {
            Some(_) => format!(
                "net pay was split between accounts and the account ending {bank} is not mapped — \
                 add it under [paystub.distribution] in glean.toml, e.g. {bank:?} = \"assets:checking:…\""
            ),
            None => format!(
                "net pay was split between banks and {bank:?} is not mapped — add it under \
                 [paystub.distribution] in glean.toml, e.g. {bank:?} = \"assets:checking:…\""
            ),
        }))?;
        match legs.iter_mut().find(|(a, _)| *a == acct) {
            Some((_, v)) => *v += *amt,
            None => legs.push((acct, *amt)),
        }
    }
    Ok(legs)
}

/// The digits of an account-suffix name or key (`...198`), or `None` for a
/// bank name.
fn suffix_digits(s: &str) -> Option<&str> {
    let d = s.trim().strip_prefix("...")?;
    (!d.is_empty() && d.chars().all(|c| c.is_ascii_digit())).then_some(d)
}

/// The `[paystub.distribution]` account for where the stub says a share of
/// the net went. An account suffix (`...198`, from a Rippling stub) matches
/// only a key with the same digits; a bank name matches the longest bank-name
/// key contained in it, case-insensitively.
fn bank_account(bank: &str, cfg: &PaystubConfig) -> Option<String> {
    if let Some(digits) = suffix_digits(bank) {
        return cfg.distribution.iter()
            .find(|(k, _)| suffix_digits(k) == Some(digits))
            .map(|(_, v)| v.clone());
    }
    let b = bank.to_lowercase();
    cfg.distribution.iter()
        .filter(|(k, _)| !k.trim().is_empty() && suffix_digits(k).is_none() && b.contains(&k.trim().to_lowercase()))
        .max_by_key(|(k, _)| k.len())
        .map(|(_, v)| v.clone())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::importer::paystub::{PaystubLayout, PrintedTotals, StubLine};
    use chrono::NaiveDate;
    use rust_decimal_macros::dec;

    fn line(section: Section, label: &str, current: Decimal) -> StubLine {
        StubLine { section, label: label.into(), current, ytd: None }
    }

    fn cfg() -> PaystubConfig {
        PaystubConfig {
            person: Some("sam".into()),
            deposit_account: Some("assets:checking:main".into()),
            ..Default::default()
        }
    }

    fn stub(lines: Vec<StubLine>, net: Decimal) -> Paystub {
        Paystub {
            layout: PaystubLayout::RipplingV1,
            employer: Some("Example Robotics Co".into()),
            pay_date: NaiveDate::from_ymd_opt(2026, 3, 13).unwrap(),
            period: Some((NaiveDate::from_ymd_opt(2026, 2, 21).unwrap(), NaiveDate::from_ymd_opt(2026, 3, 6).unwrap())),
            lines,
            current: PrintedTotals { net: Some(net), ..Default::default() },
            ytd: PrintedTotals::default(),
            distribution: vec![],
            unread: vec![],
        }
    }

    fn amount(tx: &Transaction, acct: &str) -> Decimal {
        tx.amount_on(acct)
    }

    #[test]
    fn a_reconciled_stub_books_one_balanced_split() {
        use Section::*;
        let s = stub(vec![
            line(Earning, "Salary", dec!(4000.00)),
            line(Earning, "Bonus", dec!(500.00)),
            line(Earning, "Life Deductions (Imputed-Earning)", dec!(2.00)),
            line(Tax, "Federal Income Tax", dec!(600.00)),
            line(Tax, "Colorado State Tax", dec!(150.00)),
            line(Deduction, "Medical Deductions", dec!(40.00)),
            line(Deduction, "Dental Deductions", dec!(10.00)),
            line(Deduction, "Roth 401K", dec!(300.00)),
            line(Deduction, "Long Term Disability Deductions", dec!(0.00)),
            line(Deduction, "Something Employer Paid", dec!(0.00)),
        ], dec!(3400.00));
        let b = build_paystub_transaction(&s, &cfg(), "stub.pdf").unwrap();
        let tx = &b.tx;
        assert_eq!(tx.postings.iter().map(|p| p.amount).sum::<Decimal>(), Decimal::ZERO);
        assert_eq!(amount(tx, "income:salary:sam"), dec!(-4500.00));
        assert_eq!(amount(tx, "expenses:taxes:payroll:federal"), dec!(600.00));
        assert_eq!(amount(tx, "expenses:taxes:payroll:state"), dec!(150.00));
        assert_eq!(amount(tx, "expenses:insurance:health"), dec!(50.00));
        assert_eq!(amount(tx, "assets:retirement:401k:roth"), dec!(300.00));
        assert_eq!(amount(tx, "assets:checking:main"), dec!(3400.00));
        assert_eq!(tx.postings.len(), 6, "one posting per account: {:?}", tx.postings);
        assert_eq!(tx.import_source.as_deref(), Some("paystub-rippling"));
        assert!(!tx.reviewed);
        assert_eq!(b.net_legs, vec![("assets:checking:main".to_string(), dec!(3400.00))]);
        assert_eq!(tx.notes.as_deref(), Some("pay period 2026-02-21 to 2026-03-06"));
    }

    #[test]
    fn a_reimbursement_adds_to_the_net_and_keeps_its_label() {
        let mut c = cfg();
        c.reimbursement_account = Some("expenses:education".into());
        let s = stub(vec![
            line(Section::Earning, "Salary", dec!(1000.00)),
            line(Section::Reimbursement, "Benefits Reimbursement", dec!(200.00)),
            line(Section::Reimbursement, "Tuition; Reimbursement, Spring: 2026", dec!(50.00)),
            line(Section::Tax, "Federal Income Tax", dec!(100.00)),
        ], dec!(1150.00));
        let tx = build_paystub_transaction(&s, &c, "x.pdf").unwrap().tx;
        assert_eq!(tx.postings.iter().map(|p| p.amount).sum::<Decimal>(), Decimal::ZERO);
        let p = tx.postings.iter().find(|p| p.account == "expenses:education").unwrap();
        assert_eq!(p.amount, dec!(-250.00));
        assert_eq!(p.tags, vec!["Benefits Reimbursement".to_string(), "Tuition Reimbursement Spring 2026".to_string()]);
        assert!(tx.postings.iter().filter(|p| p.account != "expenses:education").all(|p| p.tags.is_empty()));
    }

    #[test]
    fn a_zero_reimbursement_needs_no_account() {
        let s = stub(vec![
            line(Section::Earning, "Salary", dec!(10.00)),
            line(Section::Reimbursement, "Benefits Reimbursement", dec!(0.00)),
        ], dec!(10.00));
        assert!(build_paystub_transaction(&s, &cfg(), "x.pdf").is_ok());
    }

    #[test]
    fn a_stub_that_does_not_reconcile_is_refused_with_the_difference() {
        let s = stub(vec![
            line(Section::Earning, "Salary", dec!(1000.00)),
            line(Section::Tax, "Federal Income Tax", dec!(100.00)),
        ], dec!(900.01)); // made-up amount
        let e = build_paystub_transaction(&s, &cfg(), "x.pdf").unwrap_err().to_string();
        assert!(e.contains("off by -0.01") && e.contains("900.01"), "{e}"); // made-up amount
    }

    #[test]
    fn an_unknown_label_with_money_stops_the_import() {
        let s = stub(vec![
            line(Section::Earning, "Salary", dec!(1000.00)),
            line(Section::Deduction, "Pet Insurance", dec!(10.00)),
        ], dec!(990.00));
        let e = build_paystub_transaction(&s, &cfg(), "x.pdf").unwrap_err().to_string();
        assert!(e.contains("Pet Insurance"), "{e}");
    }

    #[test]
    fn missing_deposit_account_is_a_config_error() {
        let s = stub(vec![line(Section::Earning, "Salary", dec!(1.00))], dec!(1.00));
        let e = build_paystub_transaction(&s, &PaystubConfig::default(), "x.pdf").unwrap_err();
        assert!(matches!(e, GleanError::ConfigError(ref m) if m.contains("deposit_account")), "{e:?}");
    }

    #[test]
    fn rsu_only_stub_books_rsu_income_and_rsu_taxes() {
        let s = stub(vec![
            line(Section::Earning, "RSU Exercise Income", dec!(2000.00)),
            line(Section::Earning, "Salary", dec!(0.00)),
            line(Section::Tax, "Federal Income Tax", dec!(440.00)),
            line(Section::Tax, "Medicare Tax - Employee", dec!(29.00)), // made-up amount
        ], dec!(1531.00)); // made-up amount
        let tx = build_paystub_transaction(&s, &cfg(), "x.pdf").unwrap().tx;
        assert_eq!(amount(&tx, "income:rsu"), dec!(-2000.00));
        assert_eq!(amount(&tx, "expenses:taxes:rsu:federal"), dec!(440.00));
        assert_eq!(amount(&tx, "expenses:taxes:rsu:medicare"), dec!(29.00)); // made-up amount
        assert_eq!(amount(&tx, "expenses:taxes:payroll:federal"), dec!(0));
    }

    #[test]
    fn a_stub_that_does_not_add_up_names_the_rows_it_did_not_read() {
        let mut s = stub(vec![line(Section::Earning, "Salary", dec!(100.00))], dec!(99.98)); // made-up amount
        s.unread = vec![
            ("Imputed Pay".into(), dec!(1.50)),
            ("Additional Tax from Quarterly".into(), dec!(0.02)),
        ];
        let msg = build_paystub_transaction(&s, &cfg(), "x.pdf").unwrap_err().to_string();
        assert!(msg.contains("off by 0.02"), "{msg}");
        assert!(msg.contains("\"Imputed Pay\" 1.50"), "{msg}");
        assert!(msg.contains("\"Additional Tax from Quarterly\" 0.02 (the size of the gap)"), "{msg}");
        assert!(msg.contains("Nothing was imported"), "{msg}");
    }

    #[test]
    fn printed_corrections_move_the_net_by_their_sign() {
        let s = stub(vec![
            line(Section::Earning, "Salary", dec!(100.00)),
            line(Section::Adjustment, "Debits for Q4 reconciliation", dec!(0.02)),
            line(Section::Adjustment, "Credits for Q1 reconciliation", dec!(-0.01)),
        ], dec!(100.01)); // made-up amount
        let tx = build_paystub_transaction(&s, &cfg(), "x.pdf").unwrap().tx;
        assert_eq!(amount(&tx, "expenses:taxes:payroll:adjustments"), dec!(-0.01));
    }

    #[test]
    fn employer_hsa_is_money_into_the_hsa_from_benefit_income() {
        let s = stub(vec![
            line(Section::Earning, "Salary", dec!(100.00)),
            line(Section::Deduction, "Health Savings Account", dec!(20.00)),
            line(Section::EmployerBenefit, "ER HSA Contribution", dec!(500.00)),
            line(Section::EmployerBenefit, "Employee Life-Imputed", dec!(1.88)), // made-up amount
        ], dec!(80.00));
        let tx = build_paystub_transaction(&s, &cfg(), "x.pdf").unwrap().tx;
        assert_eq!(amount(&tx, "assets:hsa"), dec!(520.00));
        assert_eq!(amount(&tx, "income:benefits:employer-hsa"), dec!(-500.00));
        assert_eq!(amount(&tx, "assets:checking:main"), dec!(80.00));
    }

    #[test]
    fn a_split_deposit_books_each_bank_to_its_mapped_account() {
        let mut s = stub(vec![line(Section::Earning, "Pay Period Salary", dec!(2000.00))], dec!(2000.00));
        s.distribution = vec![("First Example Bank NA".into(), dec!(1500.00)), ("Second Example Bank".into(), dec!(500.00))];
        let mut c = cfg();
        c.distribution.insert("first example".into(), "assets:checking:first".into());
        // Unmapped second bank: an error naming it.
        let e = build_paystub_transaction(&s, &c, "x.pdf").unwrap_err().to_string();
        assert!(e.contains("Second Example Bank"), "{e}");
        c.distribution.insert("Second Example".into(), "assets:checking:main".into());
        let b = build_paystub_transaction(&s, &c, "x.pdf").unwrap();
        assert_eq!(amount(&b.tx, "assets:checking:first"), dec!(1500.00));
        assert_eq!(amount(&b.tx, "assets:checking:main"), dec!(500.00));
        assert_eq!(b.net_legs.len(), 2);
    }

    #[test]
    fn an_account_suffix_matches_only_its_own_digits() {
        let mut c = cfg();
        c.distribution.insert("...98".into(), "assets:checking:wrong".into());
        c.distribution.insert("Citibank".into(), "assets:checking:citi".into());
        assert_eq!(bank_account("...198", &c), None, "a shorter suffix is not the same account");
        c.distribution.insert("...198".into(), "assets:checking:amex".into());
        assert_eq!(bank_account("...198", &c).as_deref(), Some("assets:checking:amex"));
        assert_eq!(bank_account("Citibank NA", &c).as_deref(), Some("assets:checking:citi"));
        // A single deposit to an unmapped suffix still lands in deposit_account.
        let mut s = stub(vec![line(Section::Earning, "Salary", dec!(10.00))], dec!(10.00));
        s.distribution = vec![("...555".into(), dec!(10.00))];
        let b = build_paystub_transaction(&s, &c, "x.pdf").unwrap();
        assert_eq!(b.net_legs, vec![("assets:checking:main".to_string(), dec!(10.00))]);
    }

    #[test]
    fn a_single_unmapped_bank_lands_in_the_deposit_account() {
        let mut s = stub(vec![line(Section::Earning, "Salary", dec!(10.00))], dec!(10.00));
        s.distribution = vec![("Some Bank".into(), dec!(10.00))];
        let b = build_paystub_transaction(&s, &cfg(), "x.pdf").unwrap();
        assert_eq!(b.net_legs, vec![("assets:checking:main".to_string(), dec!(10.00))]);
    }
}
