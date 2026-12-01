//! The reporting basis: **As paid** and **Spread out** — when a cost counts.
//!
//! Every flow figure glean shows (Five Numbers, income vs expense, spending by
//! category, the pace line, scope and tag totals) is read through this module
//! when it needs to be, so the two bases can never disagree between cards.
//! Net worth is not a flow and never goes through here: it is the same under
//! both bases by construction.
//!
//! ## As paid (cash basis) — [`Basis::Paid`]
//!
//! Money crossing the boundary of the **on-budget** accounts: `assets` and
//! `liabilities` accounts not flagged `glean-is-budgeted: false`, and any
//! history account (below). A card is an
//! on-budget liability, so a card purchase counts when charged and paying the
//! card is a transfer. For each transaction:
//!
//! 1. `N` = the net of its legs on on-budget accounts. No such leg, or a net of
//!    zero, and nothing crossed the boundary: it counts for nothing. (A loss
//!    booked as `assets:vehicle → expenses:auto:depreciation` is exactly this.)
//! 2. The other legs are grouped: **income**, budgeted **expense**, **tracking
//!    asset** (an off-budget `assets` account that is property, the car),
//!    **investment** (an off-budget `assets` account that holds money set
//!    aside: a brokerage, an IRA, a 401k, an HSA) and **untracked**
//!    (off-budget liabilities such as a loan, `glean-is-budgeted: false`
//!    expenses such as taxes, equity). The cash `|N|` went to (or came from)
//!    the groups moving the other way from it — the *receivers*. A group moving
//!    the same way as the cash (a 401k leg on a paycheck, a booked loss on a
//!    sale) was paid for inside the transaction, not with the cash: it is
//!    dropped and its amount comes off the receivers, untracked first, then
//!    investment, then tracking, then income, then expense — so spending is the figure moved
//!    last. What remains sums exactly to the cash.
//! 3. Income and expense legs count as income and spending; a tracking-asset
//!    leg counts as a **Big purchase** (money out) or **money back** (a sale's
//!    proceeds, a negative big purchase); untracked and investment legs count
//!    for nothing (a loan payment is a transfer to a debt, not spending;
//!    money moved into an investment is kept, so it stays in the period's
//!    cash flow and raises the savings rate).
//!
//! **Investing is saving.** An investment deposit is a transfer, so the money
//! stays in `income − spending − big purchases`: the savings rate (gross and
//! take-home) and Three buckets → Savings include it. **A withdrawal** is the
//! same transfer the other way and counts for nothing itself; it lowers the
//! period's saving exactly by what it pays for (spending beyond what was
//! earned), never twice. A withdrawal left in checking changes no figure.
//!
//! Which off-budget assets are investments: the account's own
//! `glean-kind: investment|property` in `accounts.journal`; with none, the
//! name decides — a whole word `investment`, `brokerage`, `retirement`,
//! `401k`, `ira`, `roth`, `hsa`, `savings` or `cash` (and a few kin, see
//! `AssetKind::infer`) makes it an investment, anything else is property.
//!
//! **History counts as cash.** A year rebuilt from old spreadsheets books
//! every line against one stand-in account, because the paying account is
//! unknown. An account with `glean-kind: history` — or, with no
//! `glean-kind`, named exactly `equity:history` or `equity:history:…` (see
//! `AssetKind::infer`) — is read as an **on-budget** account, whatever its
//! tree or `glean-is-budgeted` flag: its legs count toward `N` like an
//! on-budget asset's. A history expense line is then spending, a history
//! income line income (As paid equals Spread out for a year made only of
//! them), and a bridge from history into a live savings or investment
//! account is a transfer. Net worth is assets and liabilities only, so the
//! history account never enters it.
//!
//! The off-budget test is the account's own `glean-is-budgeted` flag, exact
//! name, as everywhere else in glean (`C:C-18`): flag `assets:vehicle:civic`
//! itself, not only its parent.
//!
//! ## Spread out (accrual) — [`Basis::Spread`]
//!
//! The income statement — `income:*` and budgeted `expenses:*` legs, exactly
//! the predicates every report used before the basis existed — with two
//! changes driven by tags on the purchase transaction (on any posting; a tag
//! may be written `key:value` or `key: value`):
//!
//! - `spread: 6m` (or `1y`, or a bare number of months) — the transaction's
//!   budgeted expense legs are taken out of its month and counted in equal
//!   monthly slices over that many months, from its own month on, on the 1st.
//!   With `spread-end: 2025-09` (a purchase stolen, broken or sold early)
//!   the slices stop before that month and one line on its 1st settles the
//!   rest: each leg's amount less the slices already counted, on the same
//!   account, so the spread still adds up to the bill. An end on or after
//!   the last slice's month changes nothing; one glean cannot read, one
//!   before the purchase month, or one with no `spread` tag is ignored with
//!   a load warning.
//! - `life: 8y` with an optional `resale: 12000` — the asset legs it bought
//!   (positive `assets` legs, investments excepted — they never
//!   depreciate) are depreciated straight-line down to the resale
//!   value, one slice a month from the purchase month, counted to
//!   `[spread] depreciation_account`. Any expense or income leg the journal
//!   books against that asset later (a value mark-down, the loss or gain at
//!   sale) is **suppressed** — it is what the slices replace, so it is never
//!   counted twice. When the asset's balance reaches zero (it was sold or
//!   written off) the slices stop and one line settles the difference: the
//!   suppressed journal amount minus the slices already counted (positive: it
//!   went for less than its book value).
//!
//! Over a bought-and-sold asset's life, therefore, the Spread total equals
//! the As-paid total (big purchase − money back) equals the journal total.
//! Nothing is written to the journal: the slices exist only in this view. An
//! untagged transaction is never spread, whatever `[spread]` says — the
//! defaults there only fill in a bare `life` / `spread` tag — so Spread out
//! with nothing tagged is exactly the numbers glean showed before.
//!
//! Spreading follows the slice's date, not the purchase's: a six-month bill
//! paid in March puts a slice in May even when the view covers only May.

use crate::error::{GleanError, Result};
use crate::models::account::AssetKind;
use crate::models::config::SpreadConfig;
use crate::scope::{Basis, Scope};
use chrono::{Datelike, NaiveDate};
use rust_decimal::Decimal;
use rusqlite::Connection;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::str::FromStr;

/// What a [`FlowLine`] counts as.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FlowKind {
    /// Money earned. Amount as stored: negative (a credit).
    Income,
    /// Spending. Amount as stored: positive (a refund is negative).
    Expense,
    /// Money moved into a tracking asset (positive: a big purchase) or back
    /// out of one (negative: money back). As paid only.
    BigPurchase,
}

/// One counted amount, dated where the basis puts it.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct FlowLine {
    pub date: NaiveDate,
    /// The category (`expenses:…`, `income:…`) or, for a big purchase, the
    /// tracking asset.
    pub account: String,
    /// Signed as the journal stores it: income negative, expense positive,
    /// big purchase positive out / negative back.
    pub amount: Decimal,
    pub kind: FlowKind,
}

// ─── Tags ─────────────────────────────────────────────────────────────────

/// `key:value` or `key: value` → (lower-case key, trimmed value). A bare tag
/// (`life`) is (key, "").
pub(crate) fn tag_kv(tag: &str) -> (String, String) {
    match tag.split_once(':') {
        Some((k, v)) => (k.trim().to_ascii_lowercase(), v.trim().to_string()),
        None => (tag.trim().to_ascii_lowercase(), String::new()),
    }
}

/// A duration: `6m`, `8y`, `18` (months). Whole months, at least one.
pub fn parse_months(s: &str) -> Option<u32> {
    let t = s.trim().to_ascii_lowercase();
    let (num, mult) = if let Some(n) = t.strip_suffix('y') {
        (n, 12)
    } else if let Some(n) = t.strip_suffix("mo") {
        (n, 1)
    } else if let Some(n) = t.strip_suffix('m') {
        (n, 1)
    } else {
        (t.as_str(), 1)
    };
    let n: u32 = num.trim().parse().ok()?;
    let months = n.checked_mul(mult)?;
    (1..=1200).contains(&months).then_some(months)
}

/// A plain amount: `12000`, `12000.50`, `$12000`. No thousands separators —
/// a comma ends a tag in a journal comment.
fn parse_amount(s: &str) -> Option<Decimal> {
    let t = s.trim().trim_start_matches('$');
    let d = Decimal::from_str(t).ok()?;
    (d >= Decimal::ZERO).then_some(d)
}

/// A month: `2025-09`, exactly — four-digit year, two-digit month. The 1st
/// of it, or `None` for anything else.
pub fn parse_year_month(s: &str) -> Option<NaiveDate> {
    let t = s.trim();
    let b = t.as_bytes();
    if b.len() != 7 || b[4] != b'-' || !b.iter().enumerate().all(|(i, c)| i == 4 || c.is_ascii_digit()) {
        return None;
    }
    NaiveDate::from_ymd_opt(t[..4].parse().ok()?, t[5..].parse().ok()?, 1)
}

/// The spreading a transaction's tags ask for.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SpreadTags {
    /// `spread:` — months to spread its expense legs over.
    pub spread_months: Option<u32>,
    /// `spread-end:` — the month a spread purchase ended early (stolen,
    /// broken, sold), as the 1st of it. Only a `spread:` reads it.
    pub spread_end: Option<NaiveDate>,
    /// `life:` — months to depreciate the asset it bought over.
    pub life_months: Option<u32>,
    /// `resale:` (or `salvage:`) — the value depreciation stops at.
    pub resale: Option<Decimal>,
}

impl SpreadTags {
    /// Read the tags; a bare `spread` / `life` takes `[spread]`'s default.
    /// A value glean cannot read is ignored (the transaction is then not
    /// spread) rather than guessed at.
    pub fn read<'a>(tags: impl IntoIterator<Item = &'a str>, cfg: &SpreadConfig) -> Self {
        let mut out = SpreadTags::default();
        for tag in tags {
            let (k, v) = tag_kv(tag);
            match k.as_str() {
                "spread" => {
                    out.spread_months = if v.is_empty() { parse_months(&cfg.default_spread) } else { parse_months(&v) }
                }
                "life" => {
                    out.life_months = if v.is_empty() { parse_months(&cfg.default_life) } else { parse_months(&v) }
                }
                "resale" | "salvage" => out.resale = parse_amount(&v),
                "spread-end" => out.spread_end = parse_year_month(&v),
                _ => {}
            }
        }
        out
    }

    pub fn is_spread(&self) -> bool {
        self.spread_months.is_some() || self.life_months.is_some()
    }
}

/// Where a transaction's own spreading tags go (`life:`, `resale:`,
/// `salvage:`, `spread:`, `spread-end:` written on its first line or a comment line before
/// its first posting): each to the one posting it applies to, as if written
/// there, and a warning for any that cannot be placed.
///
/// - `life` and `resale`/`salvage` apply to the asset it bought — the one
///   positive `assets` leg — or, with none, the one positive `expenses` leg
///   (an asset booked straight to an expense, as on a posting).
/// - `spread` and `spread-end` apply to the one positive `expenses` leg.
/// - **A posting tag wins**: a key already written on any posting of the
///   transaction keeps that value and the transaction's is dropped.
/// - **Ambiguity fails loudly**: with two or more legs it could apply to (or
///   none), nothing is applied and the warning says so — glean does not
///   guess which.
///
/// `legs` are `(account, amount, posting tags)`; the result is `(index into
/// legs, tag)` pairs and the warnings, in plain words.
pub fn resolve_tx_tags(legs: &[(&str, Decimal, &[String])], tx_tags: &[String]) -> (Vec<(usize, String)>, Vec<String>) {
    let group = |k: &str| -> &'static str {
        match k {
            "life" => "life",
            "resale" | "salvage" => "resale",
            "spread-end" => "spread-end",
            _ => "spread",
        }
    };
    let on_posting: HashSet<&'static str> = legs
        .iter()
        .flat_map(|(_, _, tags)| tags.iter())
        .map(|t| tag_kv(t).0)
        .filter(|k| matches!(k.as_str(), "life" | "resale" | "salvage" | "spread" | "spread-end"))
        .map(|k| group(&k))
        .collect();
    let positive = |root: &str| -> Vec<usize> {
        (0..legs.len()).filter(|&i| in_tree(legs[i].0, root) && legs[i].1 > Decimal::ZERO).collect()
    };
    let (assets, expenses) = (positive("assets"), positive("expenses"));
    let mut out = Vec::new();
    let mut warnings = Vec::new();
    for tag in tx_tags {
        let (k, _) = tag_kv(tag);
        if on_posting.contains(group(&k)) {
            continue;
        }
        let on_expense = k == "spread" || k == "spread-end" || assets.is_empty();
        let targets = if on_expense { &expenses } else { &assets };
        let what = if on_expense { "expense postings" } else { "asset postings" };
        match targets.as_slice() {
            [one] => out.push((*one, tag.clone())),
            [] => warnings.push(format!("`{tag}` is on the transaction, but it has no posting it could apply to; write it on a posting")),
            many => warnings.push(format!(
                "`{tag}` is on the transaction, but it could apply to {} {what} ({}); write it on the one it means",
                many.len(),
                many.iter().map(|&i| legs[i].0).collect::<Vec<_>>().join(", ")
            )),
        }
    }
    (out, warnings)
}

/// What glean cannot use in a transaction's `spread-end` tags, in plain
/// words, for the load warnings. `date` is the transaction's; `tags` are
/// every spreading tag in force on it (its postings' and the placed
/// transaction-level ones). Each case is ignored by [`SpreadPlan`] — the
/// spread then runs its full length — so the warning is the only sign:
///
/// - a value that is not `YYYY-MM`;
/// - a month before the purchase's own ([`effective_end`] drops it);
/// - no `spread` tag at all (a bare `spread` counts): nothing to end.
///
/// An end on or after the spread's last slice changes nothing and is not
/// warned about: the purchase simply lasted.
pub fn spread_end_warnings(date: NaiveDate, tags: &[&str]) -> Vec<String> {
    let has_spread = tags.iter().any(|t| tag_kv(t).0 == "spread");
    let start = month_of(date);
    let mut out = Vec::new();
    for tag in tags.iter().filter(|t| tag_kv(t).0 == "spread-end") {
        let (_, v) = tag_kv(tag);
        match parse_year_month(&v) {
            None => out.push(format!(
                "`{tag}` is not a month glean can read, so it is ignored; write it as YYYY-MM, e.g. `spread-end: {}`",
                start.format("%Y-%m")
            )),
            Some(end) if end < start => out.push(format!(
                "`{tag}` is before the purchase month ({}), so it is ignored; write the month the purchase ended",
                start.format("%Y-%m")
            )),
            Some(_) if !has_spread => out.push(format!(
                "`{tag}` ends a spread, but the transaction has no `spread` tag, so it is ignored; add `spread:` or remove it"
            )),
            Some(_) => {}
        }
    }
    out
}

/// Check `[spread]` at load: both defaults must be durations glean reads, and
/// the depreciation account an expense account.
pub fn validate_spread_config(cfg: &SpreadConfig) -> Result<()> {
    for (key, v) in [("default_life", &cfg.default_life), ("default_spread", &cfg.default_spread)] {
        if parse_months(v).is_none() {
            return Err(GleanError::ConfigError(format!(
                "[spread] {key} = {v:?} is not a duration glean can read — use months or years, e.g. \"6m\" or \"8y\""
            )));
        }
    }
    let a = cfg.depreciation_account.trim();
    if !(a == "expenses" || a.starts_with("expenses:")) || a.chars().any(char::is_whitespace) {
        return Err(GleanError::ConfigError(format!(
            "[spread] depreciation_account = {:?} must be an expenses account without spaces, e.g. \"expenses:depreciation\"",
            cfg.depreciation_account
        )));
    }
    Ok(())
}

// ─── Accounts ─────────────────────────────────────────────────────────────

fn in_tree(account: &str, root: &str) -> bool {
    account.strip_prefix(root).is_some_and(|rest| rest.is_empty() || rest.starts_with(':'))
}

/// The class an account falls in, for the As-paid reading.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
enum Class {
    OnBudget,
    Untracked,
    /// An off-budget asset that holds money set aside (a brokerage, an IRA,
    /// a 401k, an HSA): money moved in is saving, not a big purchase, so it
    /// counts for nothing, like a transfer.
    Investment,
    /// An off-budget asset that is a thing (a car, a house): a big purchase.
    Tracking,
    Income,
    Expense,
}

/// `glean-is-budgeted` and `glean-kind` per account, as the `accounts` table
/// holds them. An undeclared account is budgeted (on-budget), as everywhere
/// in glean; an asset with no `glean-kind` takes its kind from its name.
pub(crate) struct Accounts {
    budgeted: HashMap<String, bool>,
    kinds: HashMap<String, AssetKind>,
}

impl Accounts {
    pub(crate) fn load(conn: &Connection) -> Result<Self> {
        let mut stmt = conn.prepare("SELECT name, is_budgeted, kind FROM accounts")?;
        let rows: Vec<(String, bool, Option<String>)> = stmt
            .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)? != 0, r.get::<_, Option<String>>(2)?)))?
            .filter_map(|r| r.ok())
            .collect();
        let mut budgeted = HashMap::new();
        let mut kinds = HashMap::new();
        for (name, b, kind) in rows {
            if let Some(k) = kind.as_deref().and_then(AssetKind::parse) {
                kinds.insert(name.clone(), k);
            }
            budgeted.insert(name, b);
        }
        Ok(Self { budgeted, kinds })
    }

    #[cfg(test)]
    pub(crate) fn with(flags: &[(&str, bool)]) -> Self {
        Self { budgeted: flags.iter().map(|(a, b)| (a.to_string(), *b)).collect(), kinds: HashMap::new() }
    }

    #[cfg(test)]
    pub(crate) fn with_kind(mut self, account: &str, kind: AssetKind) -> Self {
        self.kinds.insert(account.to_string(), kind);
        self
    }

    /// An asset that holds money set aside rather than a thing: the
    /// account's own `glean-kind`, else its name ([`AssetKind::of`]).
    pub(crate) fn is_investment(&self, account: &str) -> bool {
        AssetKind::of(account, self.kinds.get(account).copied()) == AssetKind::Investment
    }

    pub(crate) fn is_budgeted(&self, account: &str) -> bool {
        self.budgeted.get(account).copied().unwrap_or(true)
    }

    /// The account's own `glean-kind`, when `accounts.journal` gives one.
    pub(crate) fn explicit_kind(&self, account: &str) -> Option<AssetKind> {
        self.kinds.get(account).copied()
    }

    /// A budgeted expense leg, as every expense surface counts it (the bare
    /// `expenses` account included, as the category reports do).
    pub(crate) fn is_budgeted_expense(&self, account: &str) -> bool {
        in_tree(account, "expenses") && self.is_budgeted(account)
    }

    /// History stands in for an unknown paying account: the account's own
    /// `glean-kind: history`, else the name `equity:history` ([`AssetKind::of`]).
    pub(crate) fn is_history(&self, account: &str) -> bool {
        AssetKind::of(account, self.kinds.get(account).copied()) == AssetKind::History
    }

    fn class(&self, account: &str) -> Class {
        // First: a history leg is the household's cash whatever its tree or
        // `glean-is-budgeted` flag says.
        if self.is_history(account) {
            Class::OnBudget
        } else if in_tree(account, "assets") {
            if self.is_budgeted(account) {
                Class::OnBudget
            } else if self.is_investment(account) {
                Class::Investment
            } else {
                Class::Tracking
            }
        } else if in_tree(account, "liabilities") {
            if self.is_budgeted(account) { Class::OnBudget } else { Class::Untracked }
        } else if in_tree(account, "income") {
            Class::Income
        } else if self.is_budgeted_expense(account) {
            Class::Expense
        } else {
            Class::Untracked
        }
    }
}

// ─── As paid ──────────────────────────────────────────────────────────────

/// The As-paid reading of one transaction's legs: what it counts as, by
/// account, signed as stored. Empty when nothing crossed the on-budget
/// boundary. See the module docs for the rule.
pub(crate) fn classify_paid(legs: &[(String, Decimal)], accts: &Accounts) -> Vec<(FlowKind, String, Decimal)> {
    // Net per account first: two legs on one account are one movement.
    let mut net: BTreeMap<&str, Decimal> = BTreeMap::new();
    for (a, amt) in legs {
        *net.entry(a.as_str()).or_insert(Decimal::ZERO) += *amt;
    }
    let mut on_budget = Decimal::ZERO;
    let mut any_on_budget = false;
    let mut groups: BTreeMap<Class, Vec<(&str, Decimal)>> = BTreeMap::new();
    for (a, amt) in &net {
        match accts.class(a) {
            Class::OnBudget => {
                any_on_budget = true;
                on_budget += *amt;
            }
            c => groups.entry(c).or_default().push((a, *amt)),
        }
    }
    if !any_on_budget || on_budget.is_zero() {
        return Vec::new();
    }
    // Receivers move opposite to the cash: cash out (N < 0) went to legs that
    // went up.
    let dir = if on_budget < Decimal::ZERO { Decimal::ONE } else { -Decimal::ONE };

    let mut excess = Decimal::ZERO;
    let mut receivers: BTreeMap<Class, Vec<(&str, Decimal)>> = BTreeMap::new();
    for (class, legs) in groups {
        let total: Decimal = legs.iter().map(|(_, a)| *a).sum();
        if total * dir > Decimal::ZERO {
            receivers.insert(class, legs);
        } else {
            // Paid for inside the transaction: dropped, and its amount comes
            // off the receivers.
            excess += total.abs();
        }
    }
    for class in [Class::Untracked, Class::Investment, Class::Tracking, Class::Income, Class::Expense] {
        if excess.is_zero() {
            break;
        }
        let Some(legs) = receivers.get_mut(&class) else { continue };
        let total: Decimal = legs.iter().map(|(_, a)| *a).sum::<Decimal>().abs();
        let take = excess.min(total);
        excess -= take;
        if take == total {
            receivers.remove(&class);
        } else {
            reduce(legs, take, dir);
        }
    }

    let mut out = Vec::new();
    for (class, legs) in receivers {
        let kind = match class {
            Class::Income => FlowKind::Income,
            Class::Expense => FlowKind::Expense,
            Class::Tracking => FlowKind::BigPurchase,
            _ => continue,
        };
        for (a, amt) in legs {
            if !amt.is_zero() {
                out.push((kind, a.to_string(), amt));
            }
        }
    }
    out
}

/// Take `take` (positive) off the legs moving in `dir`, in proportion to their
/// size, to the cent; the largest leg absorbs the rounding.
fn reduce(legs: &mut [(&str, Decimal)], take: Decimal, dir: Decimal) {
    let movers: Vec<usize> = (0..legs.len()).filter(|&i| legs[i].1 * dir > Decimal::ZERO).collect();
    let size: Decimal = movers.iter().map(|&i| legs[i].1.abs()).sum();
    if size.is_zero() {
        return;
    }
    let largest = *movers.iter().max_by_key(|&&i| legs[i].1.abs()).expect("a receiver group has a mover");
    let mut taken = Decimal::ZERO;
    for &i in &movers {
        if i == largest {
            continue;
        }
        let share = (take * legs[i].1.abs() / size).round_dp(2);
        legs[i].1 -= dir * share;
        taken += share;
    }
    legs[largest].1 -= dir * (take - taken);
}

// ─── Loading ──────────────────────────────────────────────────────────────

/// A transaction's id, date and legs.
pub(crate) struct TxLegs {
    pub(crate) id: String,
    pub(crate) date: NaiveDate,
    pub(crate) legs: Vec<(String, Decimal)>,
}

fn fmt(d: NaiveDate) -> String {
    d.format("%Y-%m-%d").to_string()
}

/// Every transaction in `scope` dated in `[from, to]` (open where `None`),
/// with its legs, oldest first.
pub(crate) fn load_txns(conn: &Connection, scope: &Scope, from: Option<NaiveDate>, to: Option<NaiveDate>) -> Result<Vec<TxLegs>> {
    let (scope_sql, scope_params) = scope.sql(3);
    let sql = format!(
        "SELECT t.id, t.date, p.account, p.amount
         FROM transactions t JOIN postings p ON p.transaction_id = t.id
         WHERE t.date >= ?1 AND t.date <= ?2{scope_sql}
         ORDER BY t.date, t.id, p.id"
    );
    let mut values = vec![from.map(fmt).unwrap_or_default(), to.map(fmt).unwrap_or_else(|| "9999-99-99".into())];
    values.extend(scope_params);
    collect_txns(conn, &sql, &values)
}

/// Every transaction touching `account` exactly, all dates, oldest first.
fn load_txns_touching(conn: &Connection, account: &str) -> Result<Vec<TxLegs>> {
    let sql = "SELECT t.id, t.date, p.account, p.amount
         FROM transactions t JOIN postings p ON p.transaction_id = t.id
         WHERE t.id IN (SELECT transaction_id FROM postings WHERE account = ?1)
         ORDER BY t.date, t.id, p.id";
    collect_txns(conn, sql, &[account.to_string()])
}

fn collect_txns(conn: &Connection, sql: &str, values: &[String]) -> Result<Vec<TxLegs>> {
    let refs: Vec<&dyn rusqlite::ToSql> = values.iter().map(|v| v as &dyn rusqlite::ToSql).collect();
    let mut stmt = conn.prepare(sql)?;
    let rows: Vec<(String, String, String, String)> = stmt
        .query_map(refs.as_slice(), |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?
        .filter_map(|r| r.ok())
        .collect();
    let mut out: Vec<TxLegs> = Vec::new();
    for (id, date, account, amount) in rows {
        let (Ok(date), Ok(amount)) = (NaiveDate::from_str(&date), Decimal::from_str(&amount)) else { continue };
        match out.last_mut() {
            Some(t) if t.id == id => t.legs.push((account, amount)),
            _ => out.push(TxLegs { id, date, legs: vec![(account, amount)] }),
        }
    }
    Ok(out)
}

/// The spreading tags in force, per transaction id, for transactions in
/// `scope` (its dates ignored: a slice's date is what a window bounds).
fn tagged_txns(conn: &Connection, scope: &Scope, cfg: &SpreadConfig) -> Result<BTreeMap<String, SpreadTags>> {
    let undated = Scope { from: None, to: None, ..scope.clone() };
    let (scope_sql, scope_params) = undated.sql(1);
    let sql = format!(
        "SELECT p.transaction_id, pt.tag
         FROM posting_tags pt JOIN postings p ON p.id = pt.posting_id
         JOIN transactions t ON t.id = p.transaction_id
         WHERE (lower(pt.tag) LIKE 'spread%' OR lower(pt.tag) LIKE 'life%'
             OR lower(pt.tag) LIKE 'resale%' OR lower(pt.tag) LIKE 'salvage%'){scope_sql}"
    );
    let refs: Vec<&dyn rusqlite::ToSql> = scope_params.iter().map(|v| v as &dyn rusqlite::ToSql).collect();
    let mut stmt = conn.prepare(&sql)?;
    let rows: Vec<(String, String)> = stmt
        .query_map(refs.as_slice(), |r| Ok((r.get(0)?, r.get(1)?)))?
        .filter_map(|r| r.ok())
        .collect();
    let mut by_tx: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (id, tag) in rows {
        by_tx.entry(id).or_default().push(tag);
    }
    Ok(by_tx
        .into_iter()
        .map(|(id, tags)| (id, SpreadTags::read(tags.iter().map(String::as_str), cfg)))
        .filter(|(_, t)| t.is_spread())
        .collect())
}

/// True when anything in the ledger asks to be spread — the only case where
/// Spread out differs from the plain income statement.
pub(crate) fn any_spread_tags(conn: &Connection, cfg: &SpreadConfig) -> Result<bool> {
    Ok(!tagged_txns(conn, &Scope::default(), cfg)?.is_empty())
}

/// Whether a flow figure under `scope` must be read through this module, or
/// whether the plain income-statement queries already give it. Spread out
/// with nothing tagged *is* the income statement.
pub(crate) fn needs_engine(conn: &Connection, scope: &Scope, cfg: &SpreadConfig) -> Result<bool> {
    if cfg.force_engine {
        return Ok(true);
    }
    Ok(match scope.basis {
        Basis::Paid => true,
        Basis::Spread => any_spread_tags(conn, cfg)?,
    })
}

// ─── Spread out ───────────────────────────────────────────────────────────

/// One spread cost, for a "what is spread" explanation.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct SpreadItem {
    pub date: NaiveDate,
    pub payee: String,
    /// `prepaid` (a `spread:` bill) or `depreciation` (a `life:` asset).
    pub kind: &'static str,
    /// What is spread: the bill, or the cost less resale.
    pub total: Decimal,
    pub months: u32,
    /// The usual monthly slice (the last one may differ by the rounding).
    pub monthly: Decimal,
    /// For an asset that has been sold or written off: when. For a bill
    /// ended early by `spread-end`: the 1st of that month. The settling
    /// line is dated here.
    pub disposed: Option<NaiveDate>,
}

/// Everything Spread out changes, worked out once for the whole ledger.
#[derive(Default)]
struct SpreadPlan {
    /// (transaction id, account) legs the slices replace.
    suppressed: HashSet<(String, String)>,
    slices: Vec<FlowLine>,
    items: Vec<SpreadItem>,
}

fn add_months(d: NaiveDate, k: u32) -> NaiveDate {
    let total = d.year() * 12 + d.month0() as i32 + k as i32;
    NaiveDate::from_ymd_opt(total.div_euclid(12), total.rem_euclid(12) as u32 + 1, 1).expect("first of a month")
}

/// `amount` in `n` slices to the cent; the last absorbs the rounding, so the
/// slices sum to `amount` exactly.
fn slices_of(amount: Decimal, n: u32) -> Vec<Decimal> {
    let each = (amount / Decimal::from(n)).round_dp(2);
    let mut out = vec![each; n as usize];
    let rest: Decimal = each * Decimal::from(n - 1);
    out[n as usize - 1] = amount - rest;
    out
}

fn month_of(d: NaiveDate) -> NaiveDate {
    NaiveDate::from_ymd_opt(d.year(), d.month(), 1).expect("first of a month")
}

/// The `spread-end` month that changes a spread of `n` months from `start`:
/// from the purchase month up to (not including) its last slice's month.
/// Before the purchase is unusable, and on or after the last slice the
/// spread has already run its course — both `None`, so nothing changes.
fn effective_end(start: NaiveDate, n: u32, end: Option<NaiveDate>) -> Option<NaiveDate> {
    end.filter(|&e| e >= start && n > 0 && e < add_months(start, n - 1))
}

/// `amount` in `n` monthly slices from `start`, as dated lines. With an
/// [`effective_end`], the slices before its month are counted and one line
/// in it settles the rest — `amount` less those slices — so the lines
/// still sum to `amount` exactly.
fn spread_lines(amount: Decimal, n: u32, start: NaiveDate, end: Option<NaiveDate>) -> Vec<(NaiveDate, Decimal)> {
    let end = effective_end(start, n, end);
    let mut out = Vec::new();
    let mut counted = Decimal::ZERO;
    for (k, slice) in slices_of(amount, n).into_iter().enumerate() {
        let date = add_months(start, k as u32);
        if end.is_some_and(|e| date >= e) {
            break;
        }
        counted += slice;
        out.push((date, slice));
    }
    if let Some(e) = end {
        let settle = amount - counted;
        if !settle.is_zero() {
            out.push((e, settle));
        }
    }
    out
}

fn payee_of(conn: &Connection, id: &str) -> String {
    conn.query_row("SELECT payee FROM transactions WHERE id = ?1", [id], |r| r.get(0)).unwrap_or_default()
}

impl SpreadPlan {
    fn build(conn: &Connection, scope: &Scope, accts: &Accounts, cfg: &SpreadConfig) -> Result<Self> {
        let mut plan = SpreadPlan::default();
        let tagged = tagged_txns(conn, scope, cfg)?;
        if tagged.is_empty() {
            return Ok(plan);
        }
        let ids: Vec<&String> = tagged.keys().collect();
        let placeholders = (1..=ids.len()).map(|i| format!("?{i}")).collect::<Vec<_>>().join(",");
        let sql = format!(
            "SELECT t.id, t.date, p.account, p.amount
             FROM transactions t JOIN postings p ON p.transaction_id = t.id
             WHERE t.id IN ({placeholders}) ORDER BY t.date, t.id, p.id"
        );
        let values: Vec<String> = ids.iter().map(|s| s.to_string()).collect();
        for tx in collect_txns(conn, &sql, &values)? {
            let tags = &tagged[&tx.id];
            let start = month_of(tx.date);
            let mut net: BTreeMap<String, Decimal> = BTreeMap::new();
            for (a, amt) in &tx.legs {
                *net.entry(a.clone()).or_insert(Decimal::ZERO) += *amt;
            }
            let expenses: Vec<(String, Decimal)> = net
                .iter()
                .filter(|(a, d)| accts.is_budgeted_expense(a) && !d.is_zero())
                .map(|(a, d)| (a.clone(), *d))
                .collect();
            let assets: Vec<(String, Decimal)> = net
                .iter()
                // An investment never depreciates: `life:` on a brokerage
                // deposit spreads nothing.
                .filter(|(a, d)| in_tree(a, "assets") && **d > Decimal::ZERO && !accts.is_investment(a))
                .map(|(a, d)| (a.clone(), *d))
                .collect();

            if let (Some(life), false) = (tags.life_months, assets.is_empty()) {
                for (asset, cost) in assets {
                    plan.depreciate(conn, &tx, &asset, cost, life, tags.resale.unwrap_or(Decimal::ZERO), start, accts, cfg)?;
                }
            } else if let Some(n) = tags.spread_months.or(tags.life_months) {
                // A bill (or an asset booked straight to an expense): its
                // expense legs, slice by slice — ended early, and the rest
                // settled in one line, when `spread-end` says so (a `spread`
                // only: `life` on an expense leg has no end).
                let end = if tags.spread_months.is_some() { effective_end(start, n, tags.spread_end) } else { None };
                let total: Decimal = expenses.iter().map(|(_, d)| *d).sum();
                for (account, amount) in &expenses {
                    plan.suppressed.insert((tx.id.clone(), account.clone()));
                    for (date, slice) in spread_lines(*amount, n, start, end) {
                        plan.slices.push(FlowLine { date, account: account.clone(), amount: slice, kind: FlowKind::Expense });
                    }
                }
                if !expenses.is_empty() {
                    plan.items.push(SpreadItem {
                        date: tx.date,
                        payee: payee_of(conn, &tx.id),
                        kind: "prepaid",
                        total,
                        months: n,
                        monthly: (total / Decimal::from(n)).round_dp(2),
                        disposed: end,
                    });
                }
            }
        }
        Ok(plan)
    }

    /// Straight-line depreciation of `cost` on `asset` down to `resale` over
    /// `life` months from `start`; suppress the journal's own write-downs on
    /// it and settle the difference when the asset is gone.
    #[allow(clippy::too_many_arguments)]
    fn depreciate(
        &mut self,
        conn: &Connection,
        purchase: &TxLegs,
        asset: &str,
        cost: Decimal,
        life: u32,
        resale: Decimal,
        start: NaiveDate,
        accts: &Accounts,
        cfg: &SpreadConfig,
    ) -> Result<()> {
        let base = (cost - resale).max(Decimal::ZERO);
        // Later movements on the asset: write-downs (an expense or income leg
        // against it) are suppressed and add up to what the journal says the
        // asset cost the household; the balance reaching zero is the disposal.
        let mut balance = cost;
        let mut journal = Decimal::ZERO;
        let mut disposed: Option<NaiveDate> = None;
        for tx in load_txns_touching(conn, asset)? {
            if tx.id == purchase.id || tx.date < purchase.date {
                continue;
            }
            let on_asset: Decimal = tx.legs.iter().filter(|(a, _)| a == asset).map(|(_, d)| *d).sum();
            if on_asset < Decimal::ZERO {
                for (a, d) in &tx.legs {
                    if accts.is_budgeted_expense(a) || in_tree(a, "income") {
                        self.suppressed.insert((tx.id.clone(), a.clone()));
                        journal += *d;
                    }
                }
            }
            balance += on_asset;
            if disposed.is_none() && balance <= Decimal::ZERO {
                disposed = Some(tx.date);
                break;
            }
        }
        let account = cfg.depreciation_account.trim().to_string();
        let mut counted = Decimal::ZERO;
        let disposal_month = disposed.map(|d| NaiveDate::from_ymd_opt(d.year(), d.month(), 1).expect("first of a month"));
        if !base.is_zero() {
            for (k, slice) in slices_of(base, life).into_iter().enumerate() {
                let date = add_months(start, k as u32);
                if disposal_month.is_some_and(|dm| date >= dm) {
                    break;
                }
                counted += slice;
                self.slices.push(FlowLine { date, account: account.clone(), amount: slice, kind: FlowKind::Expense });
            }
        }
        if let Some(when) = disposed {
            let settle = journal - counted;
            if !settle.is_zero() {
                self.slices.push(FlowLine { date: when, account: account.clone(), amount: settle, kind: FlowKind::Expense });
            }
        }
        self.items.push(SpreadItem {
            date: purchase.date,
            payee: payee_of(conn, &purchase.id),
            kind: "depreciation",
            total: base,
            months: life,
            monthly: (base / Decimal::from(life)).round_dp(2),
            disposed,
        });
        Ok(())
    }
}

// ─── The engine ───────────────────────────────────────────────────────────

/// The later of two optional lower bounds / earlier of two upper bounds.
fn tighter(a: Option<NaiveDate>, b: Option<NaiveDate>, later: bool) -> Option<NaiveDate> {
    match (a, b) {
        (Some(x), Some(y)) => Some(if later { x.max(y) } else { x.min(y) }),
        (x, None) => x,
        (None, y) => y,
    }
}

/// Every counted amount for the transactions in `scope`, under its basis,
/// dated in `[from, to]` (inclusive; `None` is open) as well as the scope's
/// own dates.
pub fn flow_lines(
    conn: &Connection,
    scope: &Scope,
    from: Option<NaiveDate>,
    to: Option<NaiveDate>,
    cfg: &SpreadConfig,
) -> Result<Vec<FlowLine>> {
    let from = tighter(from, scope.from, true);
    let to = tighter(to, scope.to, false);
    if let (Some(f), Some(t)) = (from, to) {
        if f > t {
            return Ok(Vec::new());
        }
    }
    let accts = Accounts::load(conn)?;
    let undated = Scope { from: None, to: None, ..scope.clone() };
    let txns = load_txns(conn, &undated, from, to)?;
    let mut out = Vec::new();
    match scope.basis {
        Basis::Paid => {
            for tx in &txns {
                for (kind, account, amount) in classify_paid(&tx.legs, &accts) {
                    out.push(FlowLine { date: tx.date, account, amount, kind });
                }
            }
        }
        Basis::Spread => {
            let plan = SpreadPlan::build(conn, scope, &accts, cfg)?;
            for tx in &txns {
                for (account, amount) in &tx.legs {
                    if plan.suppressed.contains(&(tx.id.clone(), account.clone())) {
                        continue;
                    }
                    // The income statement's own predicates: `income:*`
                    // (Five Numbers and the monthly reports read the colon
                    // form) and budgeted expenses.
                    let kind = if account.starts_with("income:") {
                        FlowKind::Income
                    } else if accts.is_budgeted_expense(account) {
                        FlowKind::Expense
                    } else {
                        continue;
                    };
                    out.push(FlowLine { date: tx.date, account: account.clone(), amount: *amount, kind });
                }
            }
            out.extend(
                plan.slices
                    .into_iter()
                    .filter(|l| from.is_none_or(|f| l.date >= f) && to.is_none_or(|t| l.date <= t)),
            );
        }
    }
    Ok(out)
}

/// What Spread out is spreading for `scope`: one line per tagged bill or
/// asset, for the "how is this worked out" note.
pub fn spread_items(conn: &Connection, scope: &Scope, cfg: &SpreadConfig) -> Result<Vec<SpreadItem>> {
    let accts = Accounts::load(conn)?;
    Ok(SpreadPlan::build(conn, scope, &accts, cfg)?.items)
}

/// `[from, to_exclusive)` as the string bounds the SQL paths take, turned
/// into the inclusive dates [`flow_lines`] takes. Empty is open.
pub(crate) fn bounds(from: &str, to_exclusive: &str) -> (Option<NaiveDate>, Option<NaiveDate>) {
    let f = NaiveDate::from_str(from).ok();
    let t = NaiveDate::from_str(to_exclusive).ok().and_then(|d| d.pred_opt());
    // "9999-99-99" and other open spellings fail to parse: open.
    (f, t)
}

/// As paid, by month: the spending (expense and big-purchase lines) on
/// accounts starting with any of `prefixes` — `LIKE 'prefix%'`, the envelope
/// predicate — or, with `income`, the money earned (`income:*`, stored sign:
/// negative). Envelopes and To Be Budgeted read this: they hold money the
/// household has, so they count only money that moved. A value mark-down or
/// a booked loss on sale is never an envelope's spending, and a paycheck
/// booked gross funds the budget with its take-home.
pub(crate) fn paid_by_prefix_monthly(
    conn: &Connection,
    prefixes: &[String],
    from: NaiveDate,
    to: NaiveDate,
    income: bool,
) -> Result<HashMap<String, Decimal>> {
    let mut out: HashMap<String, Decimal> = HashMap::new();
    if !income && prefixes.is_empty() {
        return Ok(out);
    }
    let lines = flow_lines(conn, &Scope::default().with_basis(Basis::Paid), Some(from), Some(to), &SpreadConfig::default())?;
    for l in lines {
        let hit = if income {
            l.kind == FlowKind::Income && l.account.starts_with("income:")
        } else {
            l.kind != FlowKind::Income && prefixes.iter().any(|p| l.account.starts_with(p.as_str()))
        };
        if hit {
            *out.entry(l.date.format("%Y-%m").to_string()).or_insert(Decimal::ZERO) += l.amount;
        }
    }
    Ok(out)
}

/// What pay put straight into accounts the budget does not hold, by month
/// (`YYYY-MM`) and account, positive: the taxes, the 401k, the HSA — every
/// positive leg off the on-budget accounts and outside `income` in a
/// transaction that brought income into an on-budget account. These are
/// what As paid drops from a gross-booked paycheck, so take-home plus this
/// is the gross: envelopes that fill and spend themselves from pay.
///
/// A household that books only net deposits has none. Income that never
/// reached an on-budget account (a dividend reinvested in a brokerage) is
/// not pay and is skipped, as is any transaction where money left.
pub(crate) fn withheld_from_pay(
    conn: &Connection,
    from: NaiveDate,
    to: NaiveDate,
) -> Result<BTreeMap<String, BTreeMap<String, Decimal>>> {
    let accts = Accounts::load(conn)?;
    let mut out: BTreeMap<String, BTreeMap<String, Decimal>> = BTreeMap::new();
    for tx in load_txns(conn, &Scope::default(), Some(from), Some(to))? {
        let mut net: BTreeMap<&str, Decimal> = BTreeMap::new();
        for (a, amt) in &tx.legs {
            *net.entry(a.as_str()).or_insert(Decimal::ZERO) += *amt;
        }
        let mut cash = Decimal::ZERO;
        let mut any_cash = false;
        let mut income = Decimal::ZERO;
        for (a, amt) in &net {
            match accts.class(a) {
                Class::OnBudget => {
                    any_cash = true;
                    cash += *amt;
                }
                Class::Income => income += *amt,
                _ => {}
            }
        }
        if !any_cash || cash <= Decimal::ZERO || income >= Decimal::ZERO {
            continue;
        }
        let month = tx.date.format("%Y-%m").to_string();
        for (a, amt) in &net {
            if *amt > Decimal::ZERO && !matches!(accts.class(a), Class::OnBudget | Class::Income) {
                *out.entry(month.clone()).or_default().entry(a.to_string()).or_insert(Decimal::ZERO) += *amt;
            }
        }
    }
    Ok(out)
}

/// Spending lines by their first two account segments (`expenses:food`),
/// `queries::spending_between`'s grouping: the colon form only, categories
/// that net to zero or below dropped, largest first then by name.
pub(crate) fn by_two_segments(lines: &[FlowLine]) -> Vec<(String, Decimal)> {
    let mut map: BTreeMap<String, Decimal> = BTreeMap::new();
    for l in lines.iter().filter(|l| l.kind == FlowKind::Expense && l.account.starts_with("expenses:")) {
        let category: String = l.account.splitn(3, ':').take(2).collect::<Vec<_>>().join(":");
        *map.entry(category).or_insert(Decimal::ZERO) += l.amount;
    }
    let mut out: Vec<(String, Decimal)> = map.into_iter().filter(|(_, d)| *d > Decimal::ZERO).collect();
    out.sort_by(|(an, ad), (bn, bd)| bd.cmp(ad).then_with(|| an.cmp(bn)));
    out
}

/// Totals of a set of lines, as Five Numbers reads them.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FlowTotals {
    /// Positive.
    pub income: Decimal,
    /// Positive (refunds net).
    pub expenses: Decimal,
    /// Positive out, negative back.
    pub big_purchases: Decimal,
}

pub fn totals(lines: &[FlowLine]) -> FlowTotals {
    let mut t = FlowTotals::default();
    for l in lines {
        match l.kind {
            FlowKind::Income if l.account.starts_with("income:") || l.account == "income" => t.income -= l.amount,
            // Five Numbers' expense predicate is the colon form.
            FlowKind::Expense if l.account.starts_with("expenses:") => t.expenses += l.amount,
            FlowKind::BigPurchase => t.big_purchases += l.amount,
            _ => {}
        }
    }
    // `A:A-MONEY-2`: no income is 0, never -0.
    if t.income.is_zero() {
        t.income = Decimal::ZERO;
    }
    t
}

#[cfg(test)]
mod tests {
    use super::*;
    use rust_decimal_macros::dec;

    fn legs(l: &[(&str, &str)]) -> Vec<(String, Decimal)> {
        l.iter().map(|(a, d)| (a.to_string(), Decimal::from_str(d).unwrap())).collect()
    }

    /// The household of the table: a joint checking account, savings, a card,
    /// a receivable — all on budget — and a car, a 401k, a student loan and
    /// taxes, flagged off.
    fn accts() -> Accounts {
        Accounts::with(&[
            ("assets:vehicle:civic", false),
            ("assets:retirement:401k", false),
            ("liabilities:loan:student", false),
            ("expenses:taxes", false),
        ])
    }

    fn paid(l: &[(&str, &str)]) -> Vec<(FlowKind, String, Decimal)> {
        classify_paid(&legs(l), &accts())
    }

    fn one(kind: FlowKind, a: &str, d: Decimal) -> Vec<(FlowKind, String, Decimal)> {
        vec![(kind, a.to_string(), d)]
    }

    #[test]
    fn a_card_purchase_counts_when_charged() {
        assert_eq!(
            paid(&[("expenses:food", "127.43"), ("liabilities:credit:visa", "-127.43")]), // made-up amount
            one(FlowKind::Expense, "expenses:food", dec!(127.43)) // made-up amount
        );
    }

    #[test]
    fn a_card_payment_and_a_move_to_savings_are_transfers() {
        assert!(paid(&[("liabilities:credit:visa", "500"), ("assets:checking", "-500")]).is_empty());
        assert!(paid(&[("assets:savings", "2600"), ("assets:checking", "-2600")]).is_empty());
    }

    #[test]
    fn money_into_a_tracking_asset_is_a_big_purchase_and_back_out_is_money_back() {
        assert_eq!(
            paid(&[("assets:vehicle:civic", "14000"), ("assets:checking", "-14000")]),
            one(FlowKind::BigPurchase, "assets:vehicle:civic", dec!(14000))
        );
        assert_eq!(
            paid(&[("assets:checking", "6300"), ("assets:vehicle:civic", "-6300")]),
            one(FlowKind::BigPurchase, "assets:vehicle:civic", dec!(-6300))
        );
    }

    #[test]
    fn money_into_an_investment_is_saving_not_a_big_purchase() {
        let a = Accounts::with(&[("assets:investments:brokerage", false), ("assets:hsa", false)]);
        let p = |l: &[(&str, &str)]| classify_paid(&legs(l), &a);
        assert!(p(&[("assets:investments:brokerage", "2000"), ("assets:checking", "-2000")]).is_empty());
        // A withdrawal is the same transfer the other way: no money back.
        assert!(p(&[("assets:checking", "800"), ("assets:investments:brokerage", "-800")]).is_empty());
        assert!(paid(&[("assets:retirement:401k", "500"), ("assets:checking", "-500")]).is_empty());
        // A card charge split between groceries and an HSA top-up counts
        // only the groceries.
        assert_eq!(
            p(&[("expenses:food", "60"), ("assets:hsa", "40"), ("liabilities:credit:visa", "-100")]),
            one(FlowKind::Expense, "expenses:food", dec!(60))
        );
    }

    #[test]
    fn an_explicit_kind_overrides_the_name() {
        let a = Accounts::with(&[("assets:savings:boat", false), ("assets:art", false)])
            .with_kind("assets:savings:boat", AssetKind::Property)
            .with_kind("assets:art", AssetKind::Investment);
        assert_eq!(
            classify_paid(&legs(&[("assets:savings:boat", "9000"), ("assets:checking", "-9000")]), &a),
            one(FlowKind::BigPurchase, "assets:savings:boat", dec!(9000))
        );
        assert!(classify_paid(&legs(&[("assets:art", "3000"), ("assets:checking", "-3000")]), &a).is_empty());
    }

    #[test]
    fn a_history_expense_line_is_spending_and_a_history_income_line_is_income() {
        // `equity:history` by name: the paying account is unknown, so the
        // history account stands in for the household's cash.
        assert_eq!(
            paid(&[("expenses:food:groceries", "120.00"), ("equity:history", "-120.00")]),
            one(FlowKind::Expense, "expenses:food:groceries", dec!(120.00))
        );
        assert_eq!(
            paid(&[("income:salary:acme", "-5000.00"), ("equity:history", "5000.00")]),
            one(FlowKind::Income, "income:salary:acme", dec!(-5000.00))
        );
        // A sub-account of it is history too.
        assert_eq!(
            paid(&[("expenses:fitness", "40"), ("equity:history:2019", "-40")]),
            one(FlowKind::Expense, "expenses:fitness", dec!(40))
        );
    }

    #[test]
    fn a_history_bridge_to_an_investment_is_neither_spending_nor_income() {
        // The real-ledger shape: the IRA is off budget, an Investment by name.
        let a = Accounts::with(&[("assets:retirement:roth-ira", false)]);
        let p = |l: &[(&str, &str)]| classify_paid(&legs(l), &a);
        assert!(p(&[("assets:retirement:roth-ira", "-7000"), ("equity:history", "7000")]).is_empty());
        assert!(p(&[("assets:retirement:roth-ira", "7000"), ("equity:history", "-7000")]).is_empty());
        // And to an on-budget savings account: a transfer.
        assert!(paid(&[("assets:savings:bank", "-30000"), ("equity:history", "30000")]).is_empty());
    }

    #[test]
    fn an_explicit_history_kind_works_under_any_name_and_an_other_kind_turns_the_name_off() {
        let a = Accounts::with(&[])
            .with_kind("equity:spreadsheets", AssetKind::History)
            .with_kind("equity:history", AssetKind::Investment);
        assert_eq!(
            classify_paid(&legs(&[("expenses:food", "30"), ("equity:spreadsheets", "-30")]), &a),
            one(FlowKind::Expense, "expenses:food", dec!(30))
        );
        assert!(classify_paid(&legs(&[("expenses:food", "30"), ("equity:history", "-30")]), &a).is_empty());
        // Other equity stays untracked.
        assert!(paid(&[("expenses:food", "30"), ("equity:opening-balances", "-30")]).is_empty());
    }

    #[test]
    fn a_history_line_against_off_budget_flags_wins_over_the_flag() {
        // `glean-is-budgeted: false` on the history account itself does not
        // make it untracked: the kind is the account's own statement.
        let a = Accounts::with(&[("equity:history", false)]);
        assert_eq!(
            classify_paid(&legs(&[("expenses:food", "30"), ("equity:history", "-30")]), &a),
            one(FlowKind::Expense, "expenses:food", dec!(30))
        );
    }

    #[test]
    fn a_loss_booked_with_no_on_budget_leg_counts_for_nothing() {
        assert!(paid(&[("expenses:auto:depreciation", "7700"), ("assets:vehicle:civic", "-7700")]).is_empty());
    }

    #[test]
    fn a_sale_that_books_its_loss_counts_only_the_proceeds() {
        assert_eq!(
            paid(&[
                ("assets:checking", "6300"),
                ("expenses:auto:depreciation", "7700"),
                ("assets:vehicle:civic", "-14000"),
            ]),
            one(FlowKind::BigPurchase, "assets:vehicle:civic", dec!(-6300))
        );
    }

    #[test]
    fn a_gross_paycheck_counts_its_take_home_and_its_401k_leg_is_no_big_purchase() {
        assert_eq!(
            paid(&[
                ("assets:checking", "4000"),
                ("assets:retirement:401k", "500"),
                ("expenses:taxes", "500"),
                ("income:salary", "-5000"),
            ]),
            one(FlowKind::Income, "income:salary", dec!(-4000))
        );
    }

    #[test]
    fn a_split_with_a_receivable_counts_only_the_households_share() {
        assert_eq!(
            paid(&[
                ("expenses:utilities:phone", "85"),
                ("assets:receivable:sam", "75"),
                ("liabilities:credit:visa", "-160"),
            ]),
            one(FlowKind::Expense, "expenses:utilities:phone", dec!(85))
        );
    }

    #[test]
    fn a_loan_payment_to_a_tracking_liability_is_not_spending() {
        assert!(paid(&[("liabilities:loan:student", "220"), ("assets:checking", "-220")]).is_empty());
    }

    #[test]
    fn gains_posted_inside_a_tracking_account_never_crossed_the_boundary() {
        assert!(paid(&[("assets:retirement:401k", "300"), ("income:gains", "-300")]).is_empty());
    }

    #[test]
    fn a_refund_nets_against_its_category_and_a_return_inside_a_receipt_keeps_its_own_line() {
        assert_eq!(
            paid(&[("liabilities:credit:visa", "150"), ("expenses:travel", "-150")]),
            one(FlowKind::Expense, "expenses:travel", dec!(-150))
        );
        let mut got = paid(&[
            ("expenses:food", "60"),
            ("expenses:household", "40"),
            ("expenses:clothing", "-20"),
            ("assets:checking", "-80"),
        ]);
        got.sort_by(|a, b| a.1.cmp(&b.1));
        assert_eq!(got.iter().map(|x| x.2).sum::<Decimal>(), dec!(80));
        assert_eq!(got.len(), 3);
    }

    #[test]
    fn what_is_counted_always_sums_to_the_cash() {
        // Two income legs share the 1,000 of deductions in proportion.
        let got = paid(&[
            ("assets:checking", "4000.01"), // made-up amount
            ("expenses:taxes", "999.99"), // made-up amount
            ("income:salary", "-3000"),
            ("income:bonus", "-2000"),
        ]);
        assert_eq!(got.iter().map(|x| x.2).sum::<Decimal>(), dec!(-4000.01)); // made-up amount
    }

    #[test]
    fn the_budgeted_flag_is_the_accounts_own_not_its_parents() {
        let a = Accounts::with(&[("assets:vehicle", false)]);
        // `assets:vehicle:civic` is undeclared: on budget, so buying it is a
        // transfer between two on-budget accounts.
        assert!(classify_paid(&legs(&[("assets:vehicle:civic", "14000"), ("assets:checking", "-14000")]), &a).is_empty());
    }

    #[test]
    fn durations_and_tags_read_both_spellings() {
        assert_eq!(parse_months("8y"), Some(96));
        assert_eq!(parse_months("6m"), Some(6));
        assert_eq!(parse_months("18"), Some(18));
        assert_eq!(parse_months("0m"), None);
        assert_eq!(parse_months("eight"), None);
        let cfg = SpreadConfig::default();
        let t = SpreadTags::read(["life: 8y", "resale:12000"], &cfg);
        assert_eq!((t.life_months, t.resale), (Some(96), Some(dec!(12000))));
        assert_eq!(SpreadTags::read(["spread"], &cfg).spread_months, Some(12));
        assert!(!SpreadTags::read(["trip:alps", "spread: soon"], &cfg).is_spread());
    }

    #[test]
    fn slices_sum_to_the_cent() {
        let s = slices_of(dec!(130), 12);
        assert_eq!(s.iter().copied().sum::<Decimal>(), dec!(130));
        assert_eq!(s[0], dec!(10.83)); // made-up amount
        assert_eq!(s[11], dec!(10.87)); // made-up amount
        assert_eq!(add_months(NaiveDate::from_ymd_opt(2026, 11, 14).unwrap(), 3), NaiveDate::from_ymd_opt(2027, 2, 1).unwrap());
    }

    fn ym(y: i32, m: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, 1).unwrap()
    }

    #[test]
    fn spread_end_reads_both_spellings_and_only_a_year_and_month() {
        let cfg = SpreadConfig::default();
        assert_eq!(SpreadTags::read(["spread: 12m", "spread-end:2025-09"], &cfg).spread_end, Some(ym(2025, 9)));
        assert_eq!(SpreadTags::read(["spread: 12m", "spread-end: 2025-09"], &cfg).spread_end, Some(ym(2025, 9)));
        assert_eq!(SpreadTags::read(["spread", "Spread-End: 2025-09"], &cfg).spread_end, Some(ym(2025, 9)));
        for bad in ["spread-end: Sept", "spread-end: 2025-13", "spread-end: 2025-9", "spread-end: 2025-09-14", "spread-end"] {
            assert_eq!(SpreadTags::read(["spread: 12m", bad], &cfg).spread_end, None, "{bad}");
        }
        // An end alone spreads nothing.
        assert!(!SpreadTags::read(["spread-end: 2025-09"], &cfg).is_spread());
    }

    #[test]
    fn an_early_end_counts_the_slices_before_it_and_settles_the_rest_in_its_month() {
        // 1,200 over 12 months from January, stolen in April.
        let got = spread_lines(dec!(1200), 12, ym(2025, 1), Some(ym(2025, 4)));
        assert_eq!(
            got,
            vec![(ym(2025, 1), dec!(100)), (ym(2025, 2), dec!(100)), (ym(2025, 3), dec!(100)), (ym(2025, 4), dec!(900))]
        );
        // Rounded slices: what is settled is exactly what was not counted.
        let got = spread_lines(dec!(130), 12, ym(2025, 3), Some(ym(2025, 5)));
        assert_eq!(got, vec![(ym(2025, 3), dec!(10.83)), (ym(2025, 4), dec!(10.83)), (ym(2025, 5), dec!(108.34))]); // made-up amount
        // Ended in the purchase month: the whole amount, at once.
        assert_eq!(spread_lines(dec!(1200), 12, ym(2025, 1), Some(ym(2025, 1))), vec![(ym(2025, 1), dec!(1200))]);
        // A refund leg settles the same way, negative.
        let got = spread_lines(dec!(-120), 12, ym(2025, 1), Some(ym(2025, 3)));
        assert_eq!(got, vec![(ym(2025, 1), dec!(-10)), (ym(2025, 2), dec!(-10)), (ym(2025, 3), dec!(-100))]);
    }

    #[test]
    fn an_end_on_or_after_the_last_slice_or_before_the_purchase_changes_nothing() {
        let plain = spread_lines(dec!(1200), 12, ym(2025, 1), None);
        assert_eq!(plain.len(), 12);
        assert_eq!(plain[11].0, ym(2025, 12));
        for end in [ym(2025, 12), ym(2026, 1), ym(2030, 6), ym(2024, 12)] {
            assert_eq!(spread_lines(dec!(1200), 12, ym(2025, 1), Some(end)), plain, "{end}");
            assert_eq!(effective_end(ym(2025, 1), 12, Some(end)), None, "{end}");
        }
        assert_eq!(effective_end(ym(2025, 1), 12, Some(ym(2025, 11))), Some(ym(2025, 11)));
        assert_eq!(effective_end(ym(2025, 1), 12, Some(ym(2025, 1))), Some(ym(2025, 1)));
        assert_eq!(effective_end(ym(2025, 1), 12, None), None);
    }

    #[test]
    fn a_spread_end_glean_cannot_use_is_a_warning() {
        let d = NaiveDate::from_ymd_opt(2025, 3, 14).unwrap();
        let w = |tags: &[&str]| spread_end_warnings(d, tags);
        assert!(w(&["spread: 12m", "spread-end: 2025-09"]).is_empty());
        assert!(w(&["spread: 12m", "spread-end:2025-03"]).is_empty(), "the purchase month itself is fine");
        assert!(w(&["spread: 12m", "spread-end: 2031-01"]).is_empty(), "after the last slice: harmless, nothing to say");
        assert!(w(&["spread", "spread-end: 2025-09"]).is_empty(), "a bare spread counts");
        assert!(w(&["trip:alps"]).is_empty());

        let m = w(&["spread: 12m", "spread-end: Sept"]);
        assert_eq!(m.len(), 1, "{m:?}");
        assert!(m[0].contains("`spread-end: Sept`") && m[0].contains("YYYY-MM") && m[0].contains("ignored"), "{}", m[0]);

        let m = w(&["spread: 12m", "spread-end: 2025-02"]);
        assert_eq!(m.len(), 1, "{m:?}");
        assert!(m[0].contains("`spread-end: 2025-02`") && m[0].contains("before") && m[0].contains("2025-03"), "{}", m[0]);

        let m = w(&["life: 8y", "spread-end: 2025-09"]);
        assert_eq!(m.len(), 1, "{m:?}");
        assert!(m[0].contains("`spread-end: 2025-09`") && m[0].contains("no `spread`"), "{}", m[0]);
    }

    #[test]
    fn a_transaction_spread_end_goes_to_the_expense_leg_even_when_spread_is_on_a_posting() {
        let posted = vec!["spread: 12m".to_string()];
        let none: Vec<String> = Vec::new();
        let legs: Vec<(&str, Decimal, &[String])> =
            vec![("expenses:electronics", dec!(1200), posted.as_slice()), ("liabilities:credit:visa", dec!(-1200), none.as_slice())];
        let (placed, warnings) = resolve_tx_tags(&legs, &["spread-end: 2025-09".to_string()]);
        assert_eq!(placed, vec![(0, "spread-end: 2025-09".to_string())]);
        assert!(warnings.is_empty(), "{warnings:?}");
        // And a posting `spread-end` wins over the transaction's.
        let ended = vec!["spread: 12m".to_string(), "spread-end: 2025-06".to_string()];
        let legs: Vec<(&str, Decimal, &[String])> =
            vec![("expenses:electronics", dec!(1200), ended.as_slice()), ("liabilities:credit:visa", dec!(-1200), none.as_slice())];
        let (placed, _) = resolve_tx_tags(&legs, &["spread-end: 2025-09".to_string()]);
        assert!(placed.is_empty(), "{placed:?}");
    }

    #[test]
    fn spread_config_is_checked() {
        assert!(validate_spread_config(&SpreadConfig::default()).is_ok());
        let bad = SpreadConfig { default_life: "forever".into(), ..SpreadConfig::default() };
        assert!(validate_spread_config(&bad).is_err());
        let bad = SpreadConfig { depreciation_account: "assets:car".into(), ..SpreadConfig::default() };
        assert!(validate_spread_config(&bad).is_err());
    }
}
