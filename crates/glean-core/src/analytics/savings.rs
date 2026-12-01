//! Where pay went: **Taxes**, **Spent** and **Saved**, from gross pay.
//!
//! The money-flow pictures (the Sankey and the boxes) and Three buckets read
//! this. It shows facts, not intent: *saved* is money that stayed the
//! household's — it ended the period in their accounts, or it paid down a
//! loan.
//!
//! ## The identity
//!
//! Every transaction's legs sum to zero, so over any period
//!
//! ```text
//! Earned − Taxes − Spent − Big purchases = Σ pieces + timing + not placed
//! ```
//!
//! where a *piece* is the net change of one group of balance-sheet accounts
//! (positive: saved; negative: drawn). The identity holds to the cent by
//! construction; `timing` and `not_placed` say honestly what could not be
//! put anywhere else instead of letting it fail quietly.
//!
//! ## What each leg is
//!
//! - **Earned**: `income:*` legs, gross, flipped positive.
//! - **Taxes**: the `expenses:taxes` tree, whatever its `glean-is-budgeted`
//!   flag (a household that flags taxes off-budget still paid them).
//! - **Spent**: every other `expenses:*` leg.
//! - **Big purchases** (As paid): money into a tracking asset (property, a
//!   car) less money back from one. A loss booked against a falling tracking
//!   asset in the same transaction (a mark-down, a loss on sale) is folded in
//!   here rather than counted as spending, which is As paid's own rule: a
//!   value mark-down is never spending, and a car sold at a loss brings back
//!   exactly the cash it brought.
//! - **Pieces** — the balance-sheet accounts, by how locked-up the money is:
//!   - *Retirement* (`assets:retirement`, or an off-budget investment named
//!     `401k`, `403b`, `457b`, `ira`, `roth` or `retirement`),
//!   - *HSA* (`assets:hsa`, or an off-budget investment named `hsa`),
//!   - *Brokerage* (`assets:investments`, and any other off-budget
//!     investment) — these three are **Invested**;
//!   - *Cash*: the on-budget accounts (checking, savings, debit wallets,
//!     cash) **net of credit cards** (`liabilities:credit`, or any on-budget
//!     liability) — a card charge is money out of Cash, so the totals add up;
//!     an off-budget account named `savings` or `cash` with no `glean-kind`
//!     is cash too;
//!   - *Debt*: every other liability (a car loan, a mortgage); positive is
//!     principal paid down.
//!
//!   Membership comes from the account tree first (so a brokerage left
//!   undeclared, and therefore on-budget, is still a brokerage), then the
//!   account's own `glean-is-budgeted` flag and `glean-kind`, as As paid
//!   reads them.
//! - **History** (`equity:history`, or any `glean-kind: history` account)
//!   stands in for the account that paid or was paid in records rebuilt
//!   from old spreadsheets, so it is a member of **Cash** (owner ruling,
//!   2026-10-25): a history year shows earned, taxes, spent and saved like
//!   any other. `history_in_cash` says when it did.
//! - **Equity** (every other `equity:*` account): opening balances,
//!   investment gains. A transaction touching one is **not a flow**: it is
//!   left out of the breakdown whole and only counted in
//!   `excluded_transactions`, so an opening balance never inflates *saved*.
//! - **Not placed**: legs on an account in no tree glean knows.
//!
//! ## The basis
//!
//! Earned, taxes and the pieces are posting facts under both bases.
//! - **As paid** counts spending by posting too — so payroll deductions
//!   (insurance withheld from a gross-booked paycheck) are spent, though no
//!   cash moved — and property as Big purchases.
//! - **Spread out** counts spending as the Spread-out engine dates it
//!   (`basis::flow_lines`: slices of a `spread:` bill, depreciation of a
//!   `life:` asset), Big purchases is zero, and the difference from the
//!   postings — a purchase not yet spread, or slices of one bought earlier —
//!   is **timing**, shown as its own node so the identity still holds.
//!
//! Drawn is decided on the period's net: a group whose balance fell over the
//! whole window is drawn from, even if it rose in some months.

use super::basis::{Accounts, FlowKind, FlowLine};
use crate::models::account::AssetKind;
use crate::scope::Basis;
use chrono::NaiveDate;
use rust_decimal::Decimal;
use std::collections::BTreeMap;

/// One group of balance-sheet accounts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Piece {
    Retirement,
    Hsa,
    Brokerage,
    Cash,
    Debt,
}

impl Piece {
    pub const ALL: [Piece; 5] = [Piece::Retirement, Piece::Hsa, Piece::Brokerage, Piece::Cash, Piece::Debt];

    /// Retirement, HSA and brokerage: money set aside for the long term.
    pub fn is_invested(self) -> bool {
        matches!(self, Piece::Retirement | Piece::Hsa | Piece::Brokerage)
    }
}

/// What a leg is, for this reading.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Role {
    Income,
    Taxes,
    /// `budgeted` is the account's `glean-is-budgeted`: Spread out's engine
    /// counts only budgeted spending, so only those legs are re-dated.
    Expense { budgeted: bool },
    /// Property: a big purchase when bought, money back when sold.
    Tracking,
    Piece(Piece),
    Equity,
    /// An account in no tree glean knows.
    Other,
}

fn in_tree(account: &str, root: &str) -> bool {
    account.strip_prefix(root).is_some_and(|rest| rest.is_empty() || rest.starts_with(':'))
}

fn has_word(account: &str, words: &[&str]) -> bool {
    account
        .split([':', '-', '_', ' '])
        .map(|w| w.to_ascii_lowercase())
        .any(|w| words.iter().any(|k| w == *k || w.strip_suffix('s') == Some(*k)))
}

const RETIREMENT_WORDS: &[&str] = &["retirement", "401k", "403b", "457b", "ira", "roth"];
const HSA_WORDS: &[&str] = &["hsa"];
const CASH_WORDS: &[&str] = &["savings", "cash"];

/// The role of `account`, from its tree and its own metadata.
pub(crate) fn role_of(account: &str, accts: &Accounts) -> Role {
    // History stands in for the paying account in rebuilt records: cash.
    if accts.is_history(account) {
        return Role::Piece(Piece::Cash);
    }
    if in_tree(account, "equity") {
        return Role::Equity;
    }
    if in_tree(account, "income") {
        return Role::Income;
    }
    if in_tree(account, "expenses:taxes") {
        return Role::Taxes;
    }
    if in_tree(account, "expenses") {
        return Role::Expense { budgeted: accts.is_budgeted_expense(account) };
    }
    if in_tree(account, "assets") {
        if in_tree(account, "assets:retirement") {
            return Role::Piece(Piece::Retirement);
        }
        if in_tree(account, "assets:hsa") {
            return Role::Piece(Piece::Hsa);
        }
        if in_tree(account, "assets:investments") {
            return Role::Piece(Piece::Brokerage);
        }
        if accts.is_budgeted(account) {
            return Role::Piece(Piece::Cash);
        }
        let explicit = accts.explicit_kind(account);
        if AssetKind::of(account, explicit) != AssetKind::Investment {
            return Role::Tracking;
        }
        if has_word(account, HSA_WORDS) {
            return Role::Piece(Piece::Hsa);
        }
        if has_word(account, RETIREMENT_WORDS) {
            return Role::Piece(Piece::Retirement);
        }
        // Named savings or cash and not declared an investment: still cash.
        if explicit.is_none() && has_word(account, CASH_WORDS) {
            return Role::Piece(Piece::Cash);
        }
        return Role::Piece(Piece::Brokerage);
    }
    if in_tree(account, "liabilities") {
        if in_tree(account, "liabilities:credit") || accts.is_budgeted(account) {
            return Role::Piece(Piece::Cash);
        }
        return Role::Piece(Piece::Debt);
    }
    Role::Other
}

/// One piece's net change, signed: positive saved, negative drawn.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct PieceAmount {
    pub piece: Piece,
    pub amount: Decimal,
}

/// One month of the breakdown. Same identity as the whole.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize)]
pub struct SavingsMonth {
    pub month: String,
    pub earned: Decimal,
    pub taxes: Decimal,
    pub spent: Decimal,
    pub big_purchases: Decimal,
    /// Every piece, in [`Piece::ALL`] order.
    pub pieces: Vec<PieceAmount>,
    pub timing: Decimal,
    pub not_placed: Decimal,
}

/// One month's spending on one account (`expenses:…`, full name).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct SpendRow {
    pub month: String,
    pub account: String,
    pub amount: Decimal,
}

/// Where pay went over a period — see the module docs.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize)]
pub struct SavingsBreakdown {
    /// Gross, positive.
    pub earned: Decimal,
    pub taxes: Decimal,
    pub spent: Decimal,
    /// As paid only; zero under Spread out.
    pub big_purchases: Decimal,
    /// Every piece's net change over the period, in [`Piece::ALL`] order.
    pub pieces: Vec<PieceAmount>,
    /// The pieces that rose, summed.
    pub saved: Decimal,
    /// The pieces that fell, summed, positive.
    pub drawn: Decimal,
    /// Spread out only: spending the engine dates elsewhere than the
    /// postings (positive: paid now, counted later).
    pub timing: Decimal,
    /// What could not be put in a piece (an account in no known tree).
    pub not_placed: Decimal,
    /// `(saved − drawn) ÷ (earned − taxes)` — of after-tax pay. `None` under
    /// a filter that narrows the ledger, or with no after-tax pay.
    pub savings_rate: Option<Decimal>,
    /// `(income account, amount, positive)`, largest first.
    pub earned_by_account: Vec<(String, Decimal)>,
    /// `(tax account, amount)`, largest first.
    pub taxes_by_account: Vec<(String, Decimal)>,
    /// `(account, amount)` of what is not placed, largest magnitude first.
    pub not_placed_by_account: Vec<(String, Decimal)>,
    /// Transactions left out because they touch equity (opening balances,
    /// gains).
    pub excluded_transactions: usize,
    /// Cash includes a history account (records rebuilt from old sheets).
    pub history_in_cash: bool,
    /// Per month, oldest first: every month with anything in it.
    pub months: Vec<SavingsMonth>,
    /// Spending per month and account (nonzero), the rows Spent is made of.
    pub spending: Vec<SpendRow>,
}

#[derive(Default)]
struct Acc {
    earned: Decimal,
    taxes: Decimal,
    big: Decimal,
    pieces: BTreeMap<Piece, Decimal>,
    timing: Decimal,
    not_placed: Decimal,
}

/// The breakdown of `txns` (date and legs, already bounded to the period and
/// the scope), each leg's role from `role`. Under Spread out, `spread` is the
/// engine's lines for the same transactions and period. `narrowing`: the
/// scope filters the ledger (a tag, a category…), so no rate is given.
pub(crate) fn tally(
    txns: &[(NaiveDate, &[(String, Decimal)])],
    role: &dyn Fn(&str) -> Role,
    basis: Basis,
    spread: Option<&[FlowLine]>,
    narrowing: bool,
) -> SavingsBreakdown {
    let mut months: BTreeMap<String, Acc> = BTreeMap::new();
    let mut spend: BTreeMap<(String, String), Decimal> = BTreeMap::new();
    let mut earned_by: BTreeMap<String, Decimal> = BTreeMap::new();
    let mut taxes_by: BTreeMap<String, Decimal> = BTreeMap::new();
    let mut unplaced_by: BTreeMap<String, Decimal> = BTreeMap::new();
    // Spread out: the postings of budgeted spending, to swap for the engine's.
    let mut raw_budgeted: BTreeMap<(String, String), Decimal> = BTreeMap::new();
    let mut excluded = 0usize;
    let mut history_in_cash = false;

    for (date, legs) in txns {
        let month = date.format("%Y-%m").to_string();
        let acc = months.entry(month.clone()).or_default();
        // Net per account first: two legs on one account are one movement.
        let mut net: BTreeMap<&str, Decimal> = BTreeMap::new();
        for (a, amt) in legs.iter() {
            *net.entry(a.as_str()).or_insert(Decimal::ZERO) += *amt;
        }
        let roles: Vec<(&str, Decimal, Role)> = net.iter().map(|(a, d)| (*a, *d, role(a))).collect();
        history_in_cash |= net.keys().any(|a| a.starts_with("equity:") && role(a) == Role::Piece(Piece::Cash));
        // Opening balances, gains: not flows. Left out whole — but
        // under Spread out the engine still reads their spending, so their
        // budgeted legs are noted as postings too, or they would read as timing.
        if roles.iter().any(|(_, _, r)| *r == Role::Equity) {
            excluded += 1;
            if basis == Basis::Spread {
                for (a, d, r) in &roles {
                    if matches!(r, Role::Expense { budgeted: true }) {
                        *raw_budgeted.entry((month.clone(), a.to_string())).or_default() += *d;
                    }
                }
            }
            continue;
        }

        // As paid: a loss booked against a falling tracking asset is part of
        // the big purchase, not spending.
        let mut fold = Decimal::ZERO;
        if basis == Basis::Paid {
            let fall = -roles.iter().filter(|(_, _, r)| *r == Role::Tracking).map(|(_, d, _)| *d).sum::<Decimal>();
            let exp: Decimal = roles
                .iter()
                .filter(|(_, d, r)| matches!(r, Role::Expense { .. }) && *d > Decimal::ZERO)
                .map(|(_, d, _)| *d)
                .sum();
            if fall > Decimal::ZERO {
                fold = fall.min(exp);
            }
        }
        let mut fold_left = fold;

        for (a, d, r) in roles {
            match r {
                Role::Income => {
                    acc.earned -= d;
                    *earned_by.entry(a.to_string()).or_default() -= d;
                }
                Role::Taxes => {
                    acc.taxes += d;
                    *taxes_by.entry(a.to_string()).or_default() += d;
                }
                Role::Expense { budgeted } => {
                    let mut d = d;
                    if fold_left > Decimal::ZERO && d > Decimal::ZERO {
                        let take = fold_left.min(d);
                        fold_left -= take;
                        d -= take;
                        acc.big += take;
                    }
                    if budgeted && basis == Basis::Spread {
                        *raw_budgeted.entry((month.clone(), a.to_string())).or_default() += d;
                    }
                    *spend.entry((month.clone(), a.to_string())).or_default() += d;
                }
                Role::Tracking => match basis {
                    Basis::Paid => acc.big += d,
                    Basis::Spread => acc.timing += d,
                },
                Role::Piece(p) => *acc.pieces.entry(p).or_default() += d,
                _ => {
                    acc.not_placed += d;
                    *unplaced_by.entry(a.to_string()).or_default() += d;
                }
            }
        }
    }

    // Spread out: the engine's spending replaces the postings'; what moved
    // between them is timing.
    if basis == Basis::Spread {
        let mut engine: BTreeMap<(String, String), Decimal> = BTreeMap::new();
        for l in spread.unwrap_or_default() {
            if l.kind == FlowKind::Expense && in_tree(&l.account, "expenses") && !in_tree(&l.account, "expenses:taxes") {
                *engine.entry((l.date.format("%Y-%m").to_string(), l.account.clone())).or_default() += l.amount;
            }
        }
        // Untagged left-out transactions put the same amount in both maps, so
        // it cancels in the delta and never reaches Spent or timing.
        let keys: std::collections::BTreeSet<(String, String)> = engine.keys().chain(raw_budgeted.keys()).cloned().collect();
        for k in keys {
            let delta = engine.get(&k).copied().unwrap_or_default() - raw_budgeted.get(&k).copied().unwrap_or_default();
            if delta.is_zero() {
                continue;
            }
            *spend.entry(k.clone()).or_default() += delta;
            months.entry(k.0).or_default().timing -= delta;
        }
    }

    let mut spent_by_month: BTreeMap<String, Decimal> = BTreeMap::new();
    for ((m, _), d) in &spend {
        *spent_by_month.entry(m.clone()).or_default() += *d;
    }
    let pieces_of = |map: &BTreeMap<Piece, Decimal>| -> Vec<PieceAmount> {
        Piece::ALL.iter().map(|p| PieceAmount { piece: *p, amount: map.get(p).copied().unwrap_or_default() }).collect()
    };

    let mut out = SavingsBreakdown::default();
    let mut total_pieces: BTreeMap<Piece, Decimal> = BTreeMap::new();
    for (month, a) in &months {
        let spent = spent_by_month.get(month).copied().unwrap_or_default();
        let row = SavingsMonth {
            month: month.clone(),
            earned: a.earned,
            taxes: a.taxes,
            spent,
            big_purchases: a.big,
            pieces: pieces_of(&a.pieces),
            timing: a.timing,
            not_placed: a.not_placed,
        };
        let empty = row.earned.is_zero()
            && row.taxes.is_zero()
            && row.spent.is_zero()
            && row.big_purchases.is_zero()
            && row.timing.is_zero()
            && row.not_placed.is_zero()
            && row.pieces.iter().all(|p| p.amount.is_zero());
        out.earned += a.earned;
        out.taxes += a.taxes;
        out.spent += spent;
        out.big_purchases += a.big;
        out.timing += a.timing;
        out.not_placed += a.not_placed;
        for (p, d) in &a.pieces {
            *total_pieces.entry(*p).or_default() += *d;
        }
        if !empty {
            out.months.push(row);
        }
    }
    out.pieces = pieces_of(&total_pieces);
    for p in &out.pieces {
        if p.amount > Decimal::ZERO {
            out.saved += p.amount;
        } else {
            out.drawn -= p.amount;
        }
    }
    let after_tax = out.earned - out.taxes;
    out.savings_rate = (!narrowing && after_tax > Decimal::ZERO).then(|| ((out.saved - out.drawn) / after_tax).round_dp(4));

    let ranked = |m: BTreeMap<String, Decimal>| {
        let mut v: Vec<(String, Decimal)> = m.into_iter().filter(|(_, d)| !d.is_zero()).collect();
        v.sort_by(|(an, ad), (bn, bd)| bd.abs().cmp(&ad.abs()).then_with(|| an.cmp(bn)));
        v
    };
    out.earned_by_account = ranked(earned_by);
    out.taxes_by_account = ranked(taxes_by);
    out.not_placed_by_account = ranked(unplaced_by);
    out.excluded_transactions = excluded;
    out.history_in_cash = history_in_cash;
    out.spending = spend
        .into_iter()
        .filter(|(_, d)| !d.is_zero())
        .map(|((month, account), amount)| SpendRow { month, account, amount })
        .collect();
    // `A:A-MONEY-2`: never a negative zero.
    for d in [&mut out.earned, &mut out.taxes, &mut out.spent, &mut out.big_purchases, &mut out.timing, &mut out.not_placed, &mut out.drawn] {
        if d.is_zero() {
            *d = Decimal::ZERO;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use rust_decimal_macros::dec;
    use std::str::FromStr;

    /// The household of the tests: checking, a card (on budget), a 401k
    /// (Roth and after-tax), an HSA, a brokerage, a car, a car loan.
    fn accts() -> Accounts {
        Accounts::with(&[
            ("assets:checking", true),
            ("liabilities:credit:visa", true),
            ("assets:retirement:401k:roth", false),
            ("assets:retirement:401k:aftertax", false),
            ("assets:hsa", false),
            ("assets:investments:brokerage", false),
            ("assets:vehicle:civic", false),
            ("liabilities:loan:car", false),
        ])
    }

    fn d(s: &str) -> NaiveDate {
        NaiveDate::from_str(s).unwrap()
    }

    fn tx(date: &str, legs: &[(&str, &str)]) -> (NaiveDate, Vec<(String, Decimal)>) {
        (d(date), legs.iter().map(|(a, v)| (a.to_string(), Decimal::from_str(v).unwrap())).collect())
    }

    fn run(txns: &[(NaiveDate, Vec<(String, Decimal)>)], basis: Basis, spread: Option<&[FlowLine]>) -> SavingsBreakdown {
        let a = accts();
        let refs: Vec<(NaiveDate, &[(String, Decimal)])> = txns.iter().map(|(d, l)| (*d, l.as_slice())).collect();
        let b = tally(&refs, &|x| role_of(x, &a), basis, spread, false);
        assert_identity(&b);
        b
    }

    fn piece(b: &SavingsBreakdown, p: Piece) -> Decimal {
        b.pieces.iter().find(|x| x.piece == p).unwrap().amount
    }

    /// Earned − Taxes − Spent − Big = Σ pieces + timing + not placed, for the
    /// whole and for every month.
    fn assert_identity(b: &SavingsBreakdown) {
        let sum: Decimal = b.pieces.iter().map(|p| p.amount).sum();
        assert_eq!(b.earned - b.taxes - b.spent - b.big_purchases, sum + b.timing + b.not_placed, "{b:#?}");
        assert_eq!(b.saved - b.drawn, sum);
        for m in &b.months {
            let s: Decimal = m.pieces.iter().map(|p| p.amount).sum();
            assert_eq!(m.earned - m.taxes - m.spent - m.big_purchases, s + m.timing + m.not_placed, "{m:#?}");
        }
        let rows: Decimal = b.spending.iter().map(|r| r.amount).sum();
        assert_eq!(rows, b.spent, "Spent is the sum of its rows");
    }

    /// A paycheck booked gross, shaped like a real one: Roth and after-tax
    /// 401k, HSA, taxes, a benefit, net to checking.
    fn paycheck(date: &str) -> (NaiveDate, Vec<(String, Decimal)>) {
        tx(date, &[
            ("income:salary", "-5000.00"),
            ("assets:retirement:401k:roth", "800.00"),
            ("assets:retirement:401k:aftertax", "350.00"),
            ("assets:hsa", "300.00"),
            ("expenses:taxes:payroll:federal", "700.00"),
            ("expenses:taxes:payroll:state", "200.00"),
            ("expenses:insurance:life", "25.00"),
            ("assets:checking", "2625.00"),
        ])
    }

    #[test]
    fn a_gross_paycheck_splits_into_taxes_spent_and_saved() {
        for basis in [Basis::Paid, Basis::Spread] {
            let b = run(&[paycheck("2026-03-13")], basis, Some(&[
                FlowLine { date: d("2026-03-13"), account: "expenses:insurance:life".into(), amount: dec!(25.00), kind: FlowKind::Expense },
            ]));
            assert_eq!(b.earned, dec!(5000.00));
            assert_eq!(b.taxes, dec!(900.00));
            assert_eq!(b.spent, dec!(25.00), "a benefit withheld from pay is spent");
            assert_eq!(piece(&b, Piece::Retirement), dec!(1150.00));
            assert_eq!(piece(&b, Piece::Hsa), dec!(300.00));
            assert_eq!(piece(&b, Piece::Cash), dec!(2625.00));
            assert_eq!((b.saved, b.drawn, b.timing, b.not_placed), (dec!(4075.00), dec!(0), dec!(0), dec!(0)));
            // 4075 of 4100 after-tax pay.
            assert_eq!(b.savings_rate, Some(dec!(0.9939)));
        }
    }

    #[test]
    fn card_debt_sits_inside_cash() {
        // Earn 5,000, charge 3,000, pay 2,000 off: checking +3,000, the card
        // owes 1,000 more, so cash is 2,000 — what was kept.
        let b = run(&[
            tx("2026-03-01", &[("income:salary", "-5000"), ("assets:checking", "5000")]),
            tx("2026-03-05", &[("expenses:food", "3000"), ("liabilities:credit:visa", "-3000")]),
            tx("2026-03-20", &[("liabilities:credit:visa", "2000"), ("assets:checking", "-2000")]),
        ], Basis::Paid, None);
        assert_eq!(piece(&b, Piece::Cash), dec!(2000));
        assert_eq!(b.spent, dec!(3000));
        assert_eq!(b.saved, dec!(2000));
    }

    #[test]
    fn a_group_that_fell_is_drawn_from() {
        // Spending beyond pay, covered from the brokerage: the brokerage is
        // drawn from, not negative saving.
        let b = run(&[
            tx("2026-03-01", &[("income:salary", "-3000"), ("assets:checking", "3000")]),
            tx("2026-03-02", &[("assets:investments:brokerage", "-2000"), ("assets:checking", "2000")]),
            tx("2026-03-03", &[("expenses:travel", "4500"), ("assets:checking", "-4500")]),
        ], Basis::Paid, None);
        assert_eq!(piece(&b, Piece::Brokerage), dec!(-2000));
        assert_eq!(piece(&b, Piece::Cash), dec!(500));
        assert_eq!((b.saved, b.drawn), (dec!(500), dec!(2000)));
        assert_eq!(b.savings_rate, Some(dec!(-0.5)));
    }

    #[test]
    fn equity_transactions_never_move_a_piece() {
        // An opening balance and a booked gain: no flow at all.
        let b = run(&[
            tx("2026-01-01", &[("assets:checking", "30000"), ("equity:opening-balances", "-30000")]),
            tx("2026-01-31", &[("assets:investments:brokerage", "500"), ("equity:investment-gains", "-500")]),
            tx("2026-01-15", &[("income:salary", "-1000"), ("assets:checking", "1000")]),
        ], Basis::Paid, None);
        assert_eq!(piece(&b, Piece::Cash), dec!(1000), "the opening balance is not saving");
        assert_eq!(piece(&b, Piece::Brokerage), dec!(0), "a gain is not saving");
        assert_eq!(b.not_placed, dec!(0));
        assert_eq!(b.saved, dec!(1000));
    }

    #[test]
    fn history_is_cash_so_a_rebuilt_year_reads_like_any_other() {
        let b = run(&[
            tx("2024-03-01", &[("income:salary", "-4000"), ("assets:retirement:401k:roth", "500"), ("equity:history", "3500")]),
            tx("2024-03-02", &[("expenses:food:groceries", "412.38"), ("equity:history", "-412.38")]), // made-up amount
            tx("2024-12-31", &[("assets:investments:brokerage", "-1000"), ("equity:history", "1000")]),
        ], Basis::Paid, None);
        assert_eq!((b.earned, b.spent, b.not_placed), (dec!(4000), dec!(412.38), dec!(0))); // made-up amount
        assert_eq!(piece(&b, Piece::Retirement), dec!(500));
        assert_eq!(piece(&b, Piece::Cash), dec!(4087.62)); // made-up amount
        assert_eq!(piece(&b, Piece::Brokerage), dec!(-1000), "a bridge out of an account is a transfer to cash");
        assert_eq!(b.excluded_transactions, 0);
        assert!(b.history_in_cash);
    }

    #[test]
    fn under_spread_out_history_spending_is_spent_not_timing() {
        let txns = [
            tx("2024-03-01", &[("income:salary", "-1000"), ("equity:history", "1000")]),
            tx("2024-03-02", &[("expenses:food", "600"), ("equity:history", "-600")]),
        ];
        let lines = [
            FlowLine { date: d("2024-03-02"), account: "expenses:food".into(), amount: dec!(600), kind: FlowKind::Expense },
            FlowLine { date: d("2024-03-01"), account: "income:salary".into(), amount: dec!(-1000), kind: FlowKind::Income },
        ];
        let b = run(&txns, Basis::Spread, Some(&lines));
        assert_eq!((b.spent, b.timing, b.not_placed), (dec!(600), dec!(0), dec!(0)));
        assert_eq!(piece(&b, Piece::Cash), dec!(400));
    }

    #[test]
    fn a_loan_payment_is_principal_paid_down_and_interest_spent() {
        let b = run(&[
            tx("2026-03-01", &[("income:salary", "-3000"), ("assets:checking", "3000")]),
            tx("2026-03-10", &[("liabilities:loan:car", "450"), ("expenses:interest", "50"), ("assets:checking", "-500")]),
        ], Basis::Paid, None);
        assert_eq!(piece(&b, Piece::Debt), dec!(450));
        assert_eq!(b.spent, dec!(50));
        assert_eq!(piece(&b, Piece::Cash), dec!(2500));
    }

    #[test]
    fn a_financed_car_is_a_big_purchase_and_new_debt() {
        let b = run(&[
            tx("2026-03-10", &[("assets:vehicle:civic", "20000"), ("assets:checking", "-5000"), ("liabilities:loan:car", "-15000")]),
        ], Basis::Paid, None);
        assert_eq!(b.big_purchases, dec!(20000));
        assert_eq!(piece(&b, Piece::Debt), dec!(-15000));
        assert_eq!(piece(&b, Piece::Cash), dec!(-5000));
        assert_eq!(b.drawn, dec!(20000));
    }

    #[test]
    fn as_paid_folds_a_mark_down_and_a_loss_on_sale_into_big_purchases() {
        let b = run(&[
            tx("2026-03-31", &[("expenses:auto:depreciation", "2000"), ("assets:vehicle:civic", "-2000")]),
            tx("2026-04-15", &[("assets:checking", "6300"), ("expenses:auto:loss", "1700"), ("assets:vehicle:civic", "-8000")]),
        ], Basis::Paid, None);
        assert_eq!(b.spent, dec!(0), "a mark-down is never spending");
        assert_eq!(b.big_purchases, dec!(-6300), "the sale brought back its cash");
        assert_eq!(piece(&b, Piece::Cash), dec!(6300));
    }

    #[test]
    fn a_state_tax_paid_from_checking_is_taxes_not_spending() {
        let b = run(&[
            tx("2026-04-15", &[("expenses:taxes:state", "400"), ("assets:checking", "-400")]),
        ], Basis::Paid, None);
        assert_eq!((b.taxes, b.spent), (dec!(400), dec!(0)));
        assert_eq!(b.drawn, dec!(400));
        assert_eq!(b.savings_rate, None, "no after-tax pay, no rate");
    }

    #[test]
    fn spread_out_moves_spending_and_the_difference_is_timing() {
        // A 1,200 bill paid in March, spread over 12 months (100 a month).
        // The engine counts 100 in March; the posting was 1,200.
        let txns = [
            tx("2026-03-01", &[("income:salary", "-3000"), ("assets:checking", "3000")]),
            tx("2026-03-05", &[("expenses:insurance:home", "1200"), ("assets:checking", "-1200")]),
            tx("2026-03-09", &[("assets:vehicle:civic", "9000"), ("assets:checking", "-9000")]),
        ];
        let lines = [
            FlowLine { date: d("2026-03-01"), account: "expenses:insurance:home".into(), amount: dec!(100), kind: FlowKind::Expense },
            FlowLine { date: d("2026-03-01"), account: "expenses:depreciation".into(), amount: dec!(150), kind: FlowKind::Expense },
            FlowLine { date: d("2026-03-01"), account: "income:salary".into(), amount: dec!(-3000), kind: FlowKind::Income },
        ];
        let b = run(&txns, Basis::Spread, Some(&lines));
        assert_eq!(b.spent, dec!(250));
        assert_eq!(b.big_purchases, dec!(0));
        // 1,200 paid but 100 counted, 9,000 into the car but 150 counted.
        assert_eq!(b.timing, dec!(9950));
        assert_eq!(piece(&b, Piece::Cash), dec!(-7200));
        assert_eq!(b.spending.iter().find(|r| r.account == "expenses:insurance:home").unwrap().amount, dec!(100));
        // The same transactions As paid: the car is a big purchase, no timing.
        let p = run(&txns, Basis::Paid, None);
        assert_eq!((p.spent, p.big_purchases, p.timing), (dec!(1200), dec!(9000), dec!(0)));
    }

    #[test]
    fn membership_follows_the_tree_then_the_flags() {
        let a = Accounts::with(&[
            ("assets:investments:undeclared-flag", true),
            ("assets:roth-ira", false),
            ("assets:savings:emergency", false),
            ("assets:savings:emergency-fund", false),
            ("assets:fidelity-hsa", false),
            ("assets:house", false),
            ("liabilities:mortgage", false),
            ("liabilities:store-card", true),
        ])
        .with_kind("assets:savings:emergency-fund", AssetKind::Investment);
        assert_eq!(role_of("assets:investments:undeclared-flag", &a), Role::Piece(Piece::Brokerage));
        assert_eq!(role_of("assets:investments:parcl", &a), Role::Piece(Piece::Brokerage), "undeclared: the tree wins");
        assert_eq!(role_of("assets:roth-ira", &a), Role::Piece(Piece::Retirement));
        assert_eq!(role_of("assets:fidelity-hsa", &a), Role::Piece(Piece::Hsa));
        assert_eq!(role_of("assets:savings:emergency", &a), Role::Piece(Piece::Cash), "off-budget savings is still cash");
        assert_eq!(role_of("assets:savings:emergency-fund", &a), Role::Piece(Piece::Brokerage), "declared an investment");
        assert_eq!(role_of("assets:house", &a), Role::Tracking);
        assert_eq!(role_of("liabilities:mortgage", &a), Role::Piece(Piece::Debt));
        assert_eq!(role_of("liabilities:store-card", &a), Role::Piece(Piece::Cash), "an on-budget liability is a card");
        assert_eq!(role_of("equity:history:2024", &a), Role::Piece(Piece::Cash), "history stands in for cash");
        assert_eq!(role_of("equity:opening-balances", &a), Role::Equity);
        assert_eq!(role_of("expenses:taxes", &a), Role::Taxes);
        assert_eq!(role_of("receivable:bob", &a), Role::Other);
    }

    #[test]
    fn an_unknown_tree_is_not_placed_so_the_identity_still_holds() {
        let b = run(&[
            tx("2026-03-01", &[("income:salary", "-1000"), ("assets:checking", "800"), ("receivable:bob", "200")]),
        ], Basis::Paid, None);
        assert_eq!(b.not_placed, dec!(200));
        assert_eq!(b.saved, dec!(800));
    }

    #[test]
    fn drawn_is_decided_on_the_whole_period() {
        let b = run(&[
            tx("2026-03-01", &[("assets:investments:brokerage", "1000"), ("assets:checking", "-1000")]),
            tx("2026-04-01", &[("assets:investments:brokerage", "-3000"), ("assets:checking", "3000")]),
        ], Basis::Paid, None);
        assert_eq!(piece(&b, Piece::Brokerage), dec!(-2000));
        assert_eq!((b.saved, b.drawn), (dec!(2000), dec!(2000)));
        assert_eq!(b.months.len(), 2);
    }

    #[test]
    fn a_narrowing_filter_gives_no_rate() {
        let a = accts();
        let t = paycheck("2026-03-13");
        let b = tally(&[(t.0, t.1.as_slice())], &|x| role_of(x, &a), Basis::Paid, None, true);
        assert_eq!(b.savings_rate, None);
    }
}
