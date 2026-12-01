//! Safe to spend until payday — one number, with its arithmetic.
//!
//! ```text
//! safe to spend = money left in the everyday envelopes
//!               − bills due before payday that their envelope does not cover
//!               − the cushion ([safe_to_spend] cushion, default 0)
//! ```
//!
//! - **Until payday.** Payday is the next date a recurring income rule fires;
//!   failing that, the paycheck cadence read from the journal (the gap between
//!   the last two paydays, carried forward); failing that, the first of next
//!   month (the month end).
//! - **Money that has not arrived is never counted** — not the paycheck, not
//!   money owed back.
//! - **Cards.** A card purchase already came out of its envelope when it was
//!   charged (envelopes count as paid); paying the card in full is a transfer,
//!   so a card-payment rule is not a bill and takes nothing off.
//! - **Coverage is cumulative per envelope**: two bills drawing on one
//!   envelope share what is in it.
//!
//! The function is pure; `GleanStore::safe_to_spend` gathers the inputs.

use chrono::NaiveDate;
use rust_decimal::Decimal;
use serde::Serialize;
use std::collections::HashMap;

/// Where payday came from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PaydaySource {
    /// A `[[recurring]]` rule that books to an `income:` account.
    Recurring { rule: String },
    /// The gap between the last two paychecks in the journal.
    Cadence { every_days: i64 },
    /// No paycheck to go by: the first of next month.
    MonthEnd,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Payday {
    pub date: NaiveDate,
    pub source: PaydaySource,
}

/// An everyday envelope and what is left in it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct EverydayLine {
    pub envelope: String,
    pub available: Decimal,
}

/// A bill due before payday.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct BillDue {
    pub date: NaiveDate,
    pub name: String,
    pub amount: Decimal,
    /// The envelope it is paid from, when one covers its category.
    pub envelope: Option<String>,
}

/// A bill and how much of it its envelope covers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct BillLine {
    pub date: NaiveDate,
    pub name: String,
    pub amount: Decimal,
    pub envelope: Option<String>,
    /// What its envelope still held for it (after earlier bills on the same
    /// envelope).
    pub covered: Decimal,
    /// What it takes off safe to spend.
    pub gap: Decimal,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SafeToSpend {
    pub today: NaiveDate,
    pub payday: Payday,
    /// Days from today to payday.
    pub days: i64,
    pub everyday: Vec<EverydayLine>,
    /// Left in the everyday envelopes, together.
    pub pool: Decimal,
    pub bills: Vec<BillLine>,
    /// What the bills take off.
    pub bills_gap: Decimal,
    pub cushion: Decimal,
    /// pool − bills_gap − cushion.
    pub safe: Decimal,
    /// safe ÷ days, to the cent (zero when payday is today).
    pub per_day: Decimal,
}

/// Work it out. `available` is every envelope's Available this month (for
/// the bills' coverage); `everyday` names the envelopes that are spending
/// money.
pub fn compute(
    today: NaiveDate,
    payday: Payday,
    everyday: &[String],
    available: &HashMap<String, Decimal>,
    bills: &[BillDue],
    cushion: Decimal,
) -> SafeToSpend {
    let everyday: Vec<EverydayLine> = everyday
        .iter()
        .map(|e| EverydayLine { envelope: e.clone(), available: available.get(e).copied().unwrap_or(Decimal::ZERO) })
        .collect();
    let pool: Decimal = everyday.iter().map(|e| e.available).sum();
    let mut left: HashMap<&str, Decimal> = available.iter().map(|(k, v)| (k.as_str(), (*v).max(Decimal::ZERO))).collect();
    let mut sorted: Vec<&BillDue> = bills.iter().filter(|b| b.date > today && b.date < payday.date).collect();
    sorted.sort_by(|a, b| a.date.cmp(&b.date).then_with(|| a.name.cmp(&b.name)));
    let mut lines = Vec::new();
    for b in sorted {
        let have = b.envelope.as_deref().and_then(|e| left.get(e).copied()).unwrap_or(Decimal::ZERO);
        let covered = have.min(b.amount.max(Decimal::ZERO));
        if let Some(e) = b.envelope.as_deref() {
            if let Some(v) = left.get_mut(e) {
                *v -= covered;
            }
        }
        lines.push(BillLine {
            date: b.date,
            name: b.name.clone(),
            amount: b.amount,
            envelope: b.envelope.clone(),
            covered,
            gap: b.amount - covered,
        });
    }
    let bills_gap: Decimal = lines.iter().map(|l| l.gap).sum();
    let safe = pool - bills_gap - cushion;
    let days = (payday.date - today).num_days().max(0);
    let per_day = if days > 0 { (safe / Decimal::from(days)).round_dp(2) } else { Decimal::ZERO };
    SafeToSpend { today, payday, days, everyday, pool, bills: lines, bills_gap, cushion, safe, per_day }
}

/// Payday from the paychecks already in the journal: the last one plus the
/// gap before it, stepped past today. `None` without two paydays 5–40 days
/// apart.
pub fn payday_from_cadence(paydays: &[NaiveDate], today: NaiveDate) -> Option<Payday> {
    let mut d: Vec<NaiveDate> = paydays.iter().copied().filter(|x| *x <= today).collect();
    d.sort();
    d.dedup();
    let (prev, last) = match d.as_slice() {
        [.., a, b] => (*a, *b),
        _ => return None,
    };
    let gap = (last - prev).num_days();
    if !(5..=40).contains(&gap) {
        return None;
    }
    let mut next = last + chrono::Duration::days(gap);
    while next <= today {
        next += chrono::Duration::days(gap);
    }
    Some(Payday { date: next, source: PaydaySource::Cadence { every_days: gap } })
}

/// The month-end fallback: the first of next month.
pub fn payday_month_end(today: NaiveDate) -> Payday {
    use chrono::Datelike;
    let (y, m) = if today.month() == 12 { (today.year() + 1, 1) } else { (today.year(), today.month() + 1) };
    Payday { date: NaiveDate::from_ymd_opt(y, m, 1).expect("first of a month"), source: PaydaySource::MonthEnd }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rust_decimal_macros::dec;

    fn d(s: &str) -> NaiveDate {
        s.parse().unwrap()
    }

    #[test]
    fn everyday_money_less_uncovered_bills_less_the_cushion() {
        let avail = HashMap::from([
            ("Groceries".to_string(), dec!(438)), // made-up amount
            ("Eating out".to_string(), dec!(-42)), // made-up amount
            ("Electric".to_string(), dec!(150)),
            ("Phone".to_string(), dec!(0)),
        ]);
        let bills = vec![
            BillDue { date: d("2026-10-20"), name: "Electric".into(), amount: dec!(190), envelope: Some("Electric".into()) },
            BillDue { date: d("2026-10-21"), name: "Phone".into(), amount: dec!(85), envelope: Some("Phone".into()) },
            BillDue { date: d("2026-10-25"), name: "After payday".into(), amount: dec!(999), envelope: None }, // made-up amount
        ];
        let pay = Payday { date: d("2026-10-23"), source: PaydaySource::Recurring { rule: "Pay".into() } };
        let s = compute(d("2026-10-18"), pay, &["Groceries".into(), "Eating out".into()], &avail, &bills, dec!(200));
        assert_eq!(s.pool, dec!(396), "an overspent envelope counts against the pool"); // made-up amount
        assert_eq!(s.bills.len(), 2, "a bill after payday is not this stretch's");
        assert_eq!((s.bills[0].covered, s.bills[0].gap), (dec!(150), dec!(40)));
        assert_eq!(s.bills[1].gap, dec!(85));
        assert_eq!(s.safe, dec!(396) - dec!(125) - dec!(200)); // made-up amount
        assert_eq!(s.days, 5);
        assert_eq!(s.per_day, dec!(14.20)); // made-up amount
    }

    #[test]
    fn two_bills_on_one_envelope_share_it() {
        let avail = HashMap::from([("Utilities".to_string(), dec!(100))]);
        let bills = vec![
            BillDue { date: d("2026-10-10"), name: "Water".into(), amount: dec!(60), envelope: Some("Utilities".into()) },
            BillDue { date: d("2026-10-12"), name: "Internet".into(), amount: dec!(65), envelope: Some("Utilities".into()) },
        ];
        let pay = payday_month_end(d("2026-10-08"));
        let s = compute(d("2026-10-08"), pay, &[], &avail, &bills, Decimal::ZERO);
        assert_eq!((s.bills[0].gap, s.bills[1].covered, s.bills[1].gap), (dec!(0), dec!(40), dec!(25)));
        assert_eq!(s.safe, dec!(-25));
    }

    #[test]
    fn payday_from_the_paycheck_cadence_and_the_month_end_fallback() {
        let p = payday_from_cadence(&[d("2026-09-21"), d("2026-10-05")], d("2026-10-08")).unwrap();
        assert_eq!(p, Payday { date: d("2026-10-19"), source: PaydaySource::Cadence { every_days: 14 } });
        let p = payday_from_cadence(&[d("2026-08-24"), d("2026-09-07")], d("2026-10-08")).unwrap();
        assert_eq!(p.date, d("2026-10-19"), "stepped forward past today");
        assert!(payday_from_cadence(&[d("2026-10-05")], d("2026-10-08")).is_none());
        assert!(payday_from_cadence(&[d("2026-01-05"), d("2026-10-05")], d("2026-10-08")).is_none());
        assert_eq!(payday_month_end(d("2026-12-08")), Payday { date: d("2027-01-01"), source: PaydaySource::MonthEnd });
    }
}
