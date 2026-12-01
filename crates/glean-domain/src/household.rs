//! The household-side reading of a transaction — the one sign rule every
//! human-facing surface uses.
//!
//! A journal records each transaction as legs that sum to zero, so every
//! amount appears twice with opposite signs. A paycheck is `assets:checking
//! +5000` *and* `income:salary −5000`; a grocery is `expenses:food +127.43` // made-up amount
//! *and* `assets:checking −127.43`. Which leg a screen shows decides whether // made-up amount
//! the paycheck reads as money in or money out. Showing the category leg made
//! it read −5000 (the persona run's quit condition for Ruth).
//!
//! **The rule:** a transaction's household amount is its effect on what the
//! household owns — the sum of its legs on balance-sheet accounts (`assets`
//! and `liabilities` trees, the accounts net worth is made of). Money in is
//! positive, money out negative:
//!
//! | Transaction                              | Balance-sheet legs                  | Reads as               |
//! |------------------------------------------|-------------------------------------|------------------------|
//! | Paycheck into checking                   | `assets:checking +5000`             | **In** `+5000.00`      |
//! | Groceries from checking                  | `assets:checking −127.43`           | **Out** `−127.43`      | // made-up amount
//! | Groceries on a card                      | `liabilities:card −127.43`          | **Out** `−127.43`      | // made-up amount
//! | Refund on a card                         | `liabilities:card +150`             | **In** `+150.00`       |
//! | Card payment from checking               | `checking −500`, `card +500`        | **Transfer** `500.00`  |
//! | Move between two of your own accounts    | sums to zero                        | **Transfer** (unsigned)|
//! | Reclassification with no balance-sheet leg | none                              | **Internal** (no amount)|
//!
//! A transfer between the household's own accounts changes nothing it owns,
//! so it is neither in nor out: it reads as an unsigned "transfer" of the
//! amount moved, from the leg that went down to the leg that went up. A card
//! payment is exactly that — checking goes down, the debt goes down by the
//! same amount — so it is a transfer, never a charge.
//!
//! The core (journals, `--json`, the analytics engine) stays exact
//! double-entry; this module only decides what a person is shown.

use crate::models::transaction::Transaction;
use rust_decimal::Decimal;
use serde::Serialize;

/// The `assets` / `liabilities` trees — what net worth is made of. A bare
/// `assets` with no colon counts, as in `queries::net_worth_balances`.
pub fn is_balance_sheet(account: &str) -> bool {
    in_tree(account, "assets") || in_tree(account, "liabilities")
}

fn in_tree(account: &str, root: &str) -> bool {
    account.strip_prefix(root).is_some_and(|rest| rest.is_empty() || rest.starts_with(':'))
}

/// Which way the money went, from the household's side.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Flow {
    /// The household owns more afterwards (a paycheck, a refund).
    In,
    /// The household owns less afterwards (a purchase, a bill, a card charge).
    Out,
    /// Money moved between the household's own accounts; net change zero.
    Transfer,
    /// No balance-sheet leg at all (a reclassification between categories).
    Internal,
}

/// A transaction as the household sees it. Build with [`HouseholdAmount::of`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct HouseholdAmount {
    pub flow: Flow,
    /// Signed net change to what the household owns: positive in, negative
    /// out, zero for a transfer or an internal entry.
    pub amount: Decimal,
    /// For a transfer, the amount moved (positive); otherwise `|amount|`.
    pub moved: Decimal,
    /// For a transfer, the balance-sheet leg that went down (the source).
    pub from: Option<String>,
    /// For a transfer, the balance-sheet leg that went up (the destination).
    pub to: Option<String>,
}

impl HouseholdAmount {
    pub fn of(tx: &Transaction) -> Self {
        let legs: Vec<(&str, Decimal)> = tx.postings.iter().map(|p| (p.account.as_str(), p.amount)).collect();
        Self::of_legs(&legs)
    }

    /// The same reading for legs that are not (yet) a transaction — e.g. a
    /// recurring rule's `category +amount` / `offset −amount` before it is
    /// materialized, so Upcoming Bills reads like the list it will join.
    pub fn of_legs(all: &[(&str, Decimal)]) -> Self {
        let legs: Vec<&(&str, Decimal)> = all.iter().filter(|(a, _)| is_balance_sheet(a)).collect();
        if legs.is_empty() {
            return Self { flow: Flow::Internal, amount: Decimal::ZERO, moved: Decimal::ZERO, from: None, to: None };
        }
        let net: Decimal = legs.iter().map(|(_, amt)| *amt).sum();
        if net.is_zero() {
            let moved: Decimal = legs.iter().map(|(_, amt)| *amt).filter(|a| *a > Decimal::ZERO).sum();
            let from = legs.iter().min_by_key(|(_, amt)| *amt).map(|(a, _)| a.to_string());
            let to = legs.iter().max_by_key(|(_, amt)| *amt).map(|(a, _)| a.to_string());
            return Self { flow: Flow::Transfer, amount: Decimal::ZERO, moved, from, to };
        }
        Self {
            flow: if net > Decimal::ZERO { Flow::In } else { Flow::Out },
            amount: net,
            moved: net.abs(),
            from: None,
            to: None,
        }
    }

    /// Plain-text form for the CLI and TUI: `5000.00`, `-127.43`, // made-up amount
    /// `transfer 500.00`, or `—` for an internal entry. Always two decimals.
    pub fn plain(&self) -> String {
        match self.flow {
            Flow::In | Flow::Out => two_dp(self.amount),
            Flow::Transfer => format!("transfer {}", two_dp(self.moved)),
            Flow::Internal => "—".to_string(),
        }
    }
}

/// An account's balance as the household reads it, for an accounts list.
///
/// Raw hledger balances carry the double-entry sign: income is negative
/// (credits), a credit card you owe on is negative. Shown raw, "income:salary
/// −10,000" reads as a loss. So each tree gets a word and a positive figure
/// where that is the natural reading:
///
/// - `assets` — **"have"**, the balance as is (negative = overdrawn).
/// - `liabilities` — **"owe"**, the debt as a positive amount; a card in
///   credit reads as a negative owe ("owe −20.00" — you are owed).
/// - `income` — **"earned"**, positive.
/// - `expenses` — **"spent"**, positive (refunds reduce it).
/// - anything else (`equity`) — the raw balance, labelled **"balance"**.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AccountBalanceView {
    pub account: String,
    /// The household-side figure (see the type docs).
    pub amount: Decimal,
    /// "have", "owe", "earned", "spent" or "balance".
    pub label: &'static str,
    /// The raw double-entry balance, unchanged — what `--json` and hledger say.
    pub raw: Decimal,
}

impl AccountBalanceView {
    pub fn of(account: &str, raw: Decimal) -> Self {
        let (amount, label) = if in_tree(account, "assets") {
            (raw, "have")
        } else if in_tree(account, "liabilities") {
            (negate(raw), "owe")
        } else if in_tree(account, "income") {
            (negate(raw), "earned")
        } else if in_tree(account, "expenses") {
            (raw, "spent")
        } else {
            (raw, "balance")
        };
        Self { account: account.to_string(), amount, label, raw }
    }

    /// The journal's raw balance for a figure read from the household's side
    /// — what you have in an asset, what you owe on a liability (a card in
    /// credit is negative). The same flip as [`Self::of`], which is its own
    /// inverse: `glean reconcile --balance` and the desktop's Reconcile both
    /// go through here, so a statement figure means one thing everywhere.
    pub fn raw_from_side(account: &str, side: Decimal) -> Decimal {
        Self::of(account, side).amount
    }

    /// The balance in plain words, so a figure is never ambiguous: "You owe
    /// $45.00 on this card", "This card owes you $45.00 (a credit)", "You
    /// have $45.00 in this account".
    pub fn words(&self) -> String {
        let a = self.account.to_ascii_lowercase();
        let thing = if a.contains("credit") || a.contains("card") {
            "card"
        } else if a.contains("loan") || a.contains("mortgage") {
            "loan"
        } else {
            "account"
        };
        let usd = |d: Decimal| format!("${}", two_dp(d.abs()));
        match self.label {
            "owe" if self.amount > Decimal::ZERO => format!("You owe {} on this {thing}", usd(self.amount)),
            "owe" if self.amount < Decimal::ZERO => format!("This {thing} owes you {} (a credit)", usd(self.amount)),
            "owe" => format!("Nothing owed on this {thing}"),
            "have" if self.amount < Decimal::ZERO => format!("This {thing} is overdrawn by {}", usd(self.amount)),
            "have" => format!("You have {} in this {thing}", usd(self.amount)),
            _ => format!("{} {}", self.label, two_dp(self.amount)),
        }
    }
}

/// `-x` that never yields `-0` (report `A:A-MONEY-2`).
fn negate(d: Decimal) -> Decimal {
    if d.is_zero() { Decimal::ZERO } else { -d }
}

/// Two decimals, rounded (not sliced), never `-0.00`.
pub fn two_dp(d: Decimal) -> String {
    let r = d.round_dp(2);
    let r = if r.is_zero() { Decimal::ZERO } else { r };
    format!("{r:.2}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::transaction::Posting;
    use chrono::NaiveDate;
    use std::str::FromStr;

    fn d(s: &str) -> Decimal { Decimal::from_str(s).unwrap() }

    pub(crate) fn tx(legs: &[(&str, &str)]) -> Transaction {
        Transaction {
            id: uuid::Uuid::new_v4(),
            date: NaiveDate::from_ymd_opt(2026, 3, 1).unwrap(),
            payee: "X".into(), description: None, reviewed: false, reviewed_by: None,
            transfer_pair: None, reimburses: None, import_source: None, import_file: None,
            import_line: None, import_batch: None, auto_categorized: false, notes: None,
            journal_file: String::new(), journal_line: 0,
            postings: legs.iter().map(|(a, amt)| Posting {
                account: a.to_string(), amount: d(amt), currency: "USD".into(), tags: vec![],
                balance_assertion: None,
            }).collect(),
        }
    }

    #[test]
    fn a_paycheck_is_money_in() {
        let h = HouseholdAmount::of(&tx(&[("assets:checking:chase", "5000"), ("income:salary", "-5000")]));
        assert_eq!((h.flow, h.amount), (Flow::In, d("5000")));
        assert_eq!(h.plain(), "5000.00");
    }

    #[test]
    fn a_grocery_is_money_out_from_checking_or_a_card() {
        let h = HouseholdAmount::of(&tx(&[("expenses:food", "127.43"), ("assets:checking", "-127.43")])); // made-up amount
        assert_eq!((h.flow, h.amount), (Flow::Out, d("-127.43"))); // made-up amount
        assert_eq!(h.plain(), "-127.43"); // made-up amount
        let c = HouseholdAmount::of(&tx(&[("expenses:food", "127.43"), ("liabilities:credit:amex", "-127.43")])); // made-up amount
        assert_eq!((c.flow, c.amount), (Flow::Out, d("-127.43"))); // made-up amount
    }

    #[test]
    fn a_card_refund_is_money_in_whichever_category_it_landed_in() {
        for cat in ["expenses:travel", "income:uncategorized"] {
            let h = HouseholdAmount::of(&tx(&[("liabilities:credit:amex", "150"), (cat, "-150")]));
            assert_eq!((h.flow, h.amount), (Flow::In, d("150")), "{cat}");
        }
    }

    #[test]
    fn a_card_payment_from_checking_is_an_unsigned_transfer() {
        let h = HouseholdAmount::of(&tx(&[("liabilities:credit:amex", "500"), ("assets:checking", "-500")]));
        assert_eq!(h.flow, Flow::Transfer);
        assert_eq!((h.amount, h.moved), (Decimal::ZERO, d("500")));
        assert_eq!(h.from.as_deref(), Some("assets:checking"));
        assert_eq!(h.to.as_deref(), Some("liabilities:credit:amex"));
        assert_eq!(h.plain(), "transfer 500.00");
    }

    #[test]
    fn a_split_paycheck_nets_its_balance_sheet_legs() {
        let h = HouseholdAmount::of(&tx(&[
            ("assets:checking", "4000"), ("assets:retirement:401k", "500"),
            ("expenses:taxes", "500"), ("income:salary", "-5000"),
        ]));
        assert_eq!((h.flow, h.amount), (Flow::In, d("4500")));
    }

    #[test]
    fn no_balance_sheet_leg_is_internal_with_no_amount() {
        let h = HouseholdAmount::of(&tx(&[("expenses:food", "10"), ("expenses:uncategorized", "-10")]));
        assert_eq!(h.flow, Flow::Internal);
        assert_eq!(h.plain(), "—");
    }

    #[test]
    fn a_recurring_bill_and_a_recurring_paycheck_read_like_their_transactions() {
        // Materialized as `category +amount`, `offset −amount`.
        let bill = HouseholdAmount::of_legs(&[("expenses:subscriptions", d("15.99")), ("liabilities:credit:amex", d("-15.99"))]); // made-up amount
        assert_eq!((bill.flow, bill.amount), (Flow::Out, d("-15.99"))); // made-up amount
        let pay = HouseholdAmount::of_legs(&[("income:salary", d("-5000")), ("assets:checking", d("5000"))]);
        assert_eq!((pay.flow, pay.amount), (Flow::In, d("5000")));
    }

    #[test]
    fn a_figure_from_your_side_becomes_the_journals_sign_and_reads_back_in_words() {
        let card = "liabilities:credit:amex";
        assert_eq!(AccountBalanceView::raw_from_side(card, d("45")), d("-45"));
        assert_eq!(AccountBalanceView::raw_from_side(card, d("-45")), d("45"));
        assert_eq!(AccountBalanceView::raw_from_side("assets:checking", d("45")), d("45"));
        let w = |a: &str, side: &str| AccountBalanceView::of(a, AccountBalanceView::raw_from_side(a, d(side))).words();
        assert_eq!(w(card, "45"), "You owe $45.00 on this card");
        assert_eq!(w(card, "-45"), "This card owes you $45.00 (a credit)");
        assert_eq!(w(card, "0"), "Nothing owed on this card");
        assert_eq!(w("liabilities:loan:car", "9000"), "You owe $9000.00 on this loan");
        assert_eq!(w("assets:checking", "45"), "You have $45.00 in this account");
        assert_eq!(w("assets:checking", "-12.5"), "This account is overdrawn by $12.50"); // made-up amount
    }

    #[test]
    fn assetsfoo_is_not_the_assets_tree() {
        assert!(is_balance_sheet("assets"));
        assert!(is_balance_sheet("liabilities:credit:amex"));
        assert!(!is_balance_sheet("assetsfoo:x"));
        assert!(!is_balance_sheet("expenses:assets"));
    }

    #[test]
    fn account_balances_read_from_the_household_side() {
        let v = |a: &str, raw: &str| { let x = AccountBalanceView::of(a, d(raw)); (x.amount, x.label) };
        assert_eq!(v("income:salary", "-10000"), (d("10000"), "earned"));
        assert_eq!(v("liabilities:credit:amex", "-1006.59"), (d("1006.59"), "owe")); // made-up amount
        assert_eq!(v("assets:checking", "8049.28"), (d("8049.28"), "have")); // made-up amount
        assert_eq!(v("expenses:food", "127.43"), (d("127.43"), "spent")); // made-up amount
        assert_eq!(v("equity:opening", "-100"), (d("-100"), "balance"));
        assert_eq!(v("income:salary", "0").0.to_string(), "0", "never -0");
    }

    #[test]
    fn two_dp_rounds_and_never_prints_minus_zero() {
        assert_eq!(two_dp(d("4800.0")), "4800.00");
        assert_eq!(two_dp(d("-0.001")), "0.00");
        assert_eq!(two_dp(d("1.005")), "1.00"); // banker's rounding, as rust_decimal does
    }
}
