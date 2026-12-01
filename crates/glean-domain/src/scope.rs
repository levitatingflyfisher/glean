//! `Scope` — which transactions a view is about.
//!
//! The PRD's line is the contract: *"Tag views use the same chart types as
//! category views — it's the same analytics engine, just filtered
//! differently."* A `Scope` is that filter. Every aggregate behind the Insights
//! screen, Five Numbers and `glean status` takes one; `Scope::default()` is
//! "everything" and compiles to no SQL at all, so the unscoped answer is the
//! exact query that ran before scoping existed.
//!
//! ## Semantics — a scope selects *transactions*, aggregates read their legs
//!
//! A transaction is **in scope** when it satisfies every non-empty field:
//!
//! - `tags` — **all of** them. A transaction carries a tag when *any* of its
//!   postings does. Glean writes a tag on every posting, but a hand-edited
//!   journal tagged on one leg still counts the whole transaction.
//! - `accounts` — **any of** them, matched as account *trees*: `liabilities:amex`
//!   matches `liabilities:amex` and `liabilities:amex:joint`, never
//!   `liabilities:amexgold`. A transaction is in when any posting is in one of
//!   the trees. So `--account liabilities:credit:amex` is "everything charged
//!   to the Amex"; `--account expenses:food` is "every transaction with a food
//!   leg" — and a split's *other* legs come with it, because the scope picks
//!   transactions, not postings. For one category's own total, read that
//!   category's row of Spending by Category instead.
//! - `categories` — **any of** them, matched as account trees exactly like
//!   `accounts`, and ANDed with `accounts`: "category Food or Gas, and
//!   account Amex" is every Amex transaction with a food or a gas leg. Kept
//!   apart from `accounts` because both are any-of lists — putting a category
//!   and a card in one list would OR them, widening the view instead.
//! - `payee_contains` — case-insensitive substring of the payee, Unicode-aware
//!   ("zürich" matches "ZÜRICH"): both sides go through Rust's
//!   `to_lowercase` (the `glean_fold` SQL function). Accents still matter.
//! - `from` / `to` — inclusive transaction dates.
//!
//! The flow aggregates (income, expenses, spending by category) then sum the
//! in-scope transactions' `income:*` / `expenses:*` postings under exactly the
//! rules they always use — refunds net against charges, `is_budgeted = false`
//! expense accounts stay out.
//!
//! ## Net worth is never scoped
//!
//! Net worth is the balance of *accounts* at an instant, not a flow of
//! transactions. The asset/liability legs of a subset of transactions don't
//! add up to anyone's net worth — for a trip they are just the negative of what
//! the trip cost. So a scoped Five Numbers reports the **whole-ledger** net
//! worth at the end of its period, and the surfaces say so: `glean status`
//! labels it, the Insights screen hides its net-worth card while a scope is on.
//!
//! ## Basis is part of the scope, but it is not a filter
//!
//! `basis` says *how* the in-scope money is counted — [`Basis::Paid`] (as it
//! crossed the boundary of the on-budget accounts) or [`Basis::Spread`]
//! (the income statement, with tagged costs spread over the months they
//! cover). It rides in the one shared scope so every card, screen and
//! command counts the same way, but it selects no transactions: it is left
//! out of [`Scope::is_everything`], [`Scope::sql`] and the filter part of
//! [`Scope::describe`]. See `crate::analytics::basis`.

use crate::error::{GleanError, Result};
use chrono::NaiveDate;

/// How money is counted — one switch for every surface.
///
/// - `Paid` — **As paid (cash basis)**: money crossing the boundary of the
///   on-budget accounts (`glean-is-budgeted` not false), card purchases
///   counted when charged. Money moved into a tracking asset (a car) is a
///   "Big purchase"; money back from one is "money back".
/// - `Spread` — **Spread out (accrual)**: the income statement (`income:*`,
///   `expenses:*`), with costs tagged `spread:` / `life:` spread over the
///   months they cover. With nothing tagged it is exactly the numbers glean
///   showed before the basis existed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Basis {
    #[default]
    Paid,
    Spread,
}

impl Basis {
    /// The default every surface starts from (and the CLI, TUI and desktop
    /// app all read): As paid.
    pub const DEFAULT: Basis = Basis::Paid;

    pub fn is_default(&self) -> bool {
        *self == Basis::DEFAULT
    }

    /// `paid` / `spread` — the CLI flag's and the JSON's spelling.
    pub fn as_str(self) -> &'static str {
        match self {
            Basis::Paid => "paid",
            Basis::Spread => "spread",
        }
    }

    /// The label people see.
    pub fn label(self) -> &'static str {
        match self {
            Basis::Paid => "As paid (cash basis)",
            Basis::Spread => "Spread out (accrual)",
        }
    }

    /// The one-line note that goes with the label.
    pub fn hint(self) -> &'static str {
        match self {
            Basis::Paid => "Counts money when it leaves your everyday accounts; card purchases count when charged.",
            Basis::Spread => "Spreads big purchases over their life (depreciation) and yearly bills over the months they cover.",
        }
    }

    /// Short label for headers and switches ("As paid" / "Spread out").
    pub fn short_label(self) -> &'static str {
        match self {
            Basis::Paid => "As paid",
            Basis::Spread => "Spread out",
        }
    }

    /// What every Five Numbers surface must say under this basis, if
    /// anything. Under Spread out a cost is counted in months other than the
    /// one the money moved, so the month's cash flow no longer equals the
    /// change in net worth, and a surface must not imply that it does.
    pub fn cash_flow_note(self) -> Option<&'static str> {
        match self {
            Basis::Paid => None,
            Basis::Spread => Some(
                "Spread out moves costs into the months they cover, so kept (cash flow) will not equal the change in net worth.",
            ),
        }
    }
}

/// Canonical screen families for reporting-basis applicability (`GL-12`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BasisSurface {
    Flows,
    Envelopes,
    Register,
    Balances,
    Tithing,
}

/// Shared metadata explaining why a surface fixes or ignores the basis switch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub struct BasisFixedPolicy {
    pub fixed_basis: Option<Basis>,
    pub short: &'static str,
    pub reason: &'static str,
}

impl BasisSurface {
    /// Canonical basis applicability policy shared across desktop, TUI, and CLI.
    pub const fn fixed_policy(self) -> Option<BasisFixedPolicy> {
        match self {
            BasisSurface::Flows => None,
            BasisSurface::Envelopes => Some(BasisFixedPolicy {
                fixed_basis: Some(Basis::Paid),
                short: "Envelopes count as paid",
                reason: "Envelopes always count money as paid: they hold money you have.",
            }),
            BasisSurface::Register => Some(BasisFixedPolicy {
                fixed_basis: Some(Basis::Paid),
                short: "A register lists as paid",
                reason: "A register lists each transaction as it was paid.",
            }),
            BasisSurface::Balances => Some(BasisFixedPolicy {
                fixed_basis: None,
                short: "Same either way here",
                reason: "Balances and net worth are the same either way, so counting doesn\u{2019}t apply here.",
            }),
            BasisSurface::Tithing => Some(BasisFixedPolicy {
                fixed_basis: None,
                short: "Same either way here",
                reason: "Tithing follows [tithing] in glean.toml - the income and giving accounts it names - so it is the same whichever way spending is counted.",
            }),
        }
    }
}

impl std::str::FromStr for Basis {
    type Err = String;
    fn from_str(s: &str) -> std::result::Result<Self, String> {
        match s.trim().to_ascii_lowercase().as_str() {
            "paid" | "as-paid" | "cash" => Ok(Basis::Paid),
            "spread" | "spread-out" | "accrual" => Ok(Basis::Spread),
            other => Err(format!("unknown basis {other:?}: use paid or spread")),
        }
    }
}

/// Which transactions a view covers. `Scope::default()` covers all of them.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Scope {
    /// `key:value` tags; a transaction must carry **all** of them.
    pub tags: Vec<String>,
    /// Category (expense/income) trees; a transaction must touch **any** of
    /// them. ANDed with `accounts`. Left out of serialized output when empty,
    /// so JSON written before it existed is unchanged.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub categories: Vec<String>,
    /// Account trees; a transaction must touch **any** of them.
    pub accounts: Vec<String>,
    /// Case-insensitive payee substring.
    pub payee_contains: Option<String>,
    /// First date in scope (inclusive).
    pub from: Option<NaiveDate>,
    /// Last date in scope (inclusive).
    pub to: Option<NaiveDate>,
    /// How the in-scope money is counted. Not a filter — see the module docs.
    /// Left out of serialized output at the default, so JSON written before
    /// it existed is unchanged.
    #[serde(skip_serializing_if = "Basis::is_default")]
    pub basis: Basis,
}

impl Scope {
    /// Everything — the same as `Scope::default()`.
    pub fn everything() -> Self {
        Self::default()
    }

    /// Transactions carrying `tag`.
    pub fn tag(tag: &str) -> Self {
        Self { tags: vec![tag.to_string()], ..Self::default() }
    }

    /// This scope counted under `basis`.
    pub fn with_basis(mut self, basis: Basis) -> Self {
        self.basis = basis;
        self
    }

    /// True when this scope filters nothing out. The basis is not a filter,
    /// so it plays no part.
    pub fn is_everything(&self) -> bool {
        self.tags.is_empty()
            && self.categories.is_empty()
            && self.accounts.is_empty()
            && self.payee_contains.as_deref().is_none_or(|p| p.trim().is_empty())
            && self.from.is_none()
            && self.to.is_none()
    }

    /// Reject what can't be a filter: a malformed tag, an account with
    /// whitespace, `from` after `to`.
    pub fn validate(&self) -> Result<()> {
        for tag in &self.tags {
            crate::validation::validate_tag(tag)?;
        }
        for acct in self.categories.iter().chain(&self.accounts) {
            let a = acct.trim_end_matches(':');
            if a.is_empty() || a.chars().any(char::is_whitespace) {
                return Err(GleanError::ValidationError(format!(
                    "scope account must be a non-empty account name without spaces: {acct:?}"
                )));
            }
        }
        if let (Some(f), Some(t)) = (self.from, self.to) {
            if f > t {
                return Err(GleanError::ValidationError(format!(
                    "scope starts ({f}) after it ends ({t})"
                )));
            }
        }
        Ok(())
    }

    /// One line a person can read: `tag trip:x · account liabilities:amex`.
    /// Empty for [`Scope::everything`].
    pub fn describe(&self) -> String {
        let mut parts: Vec<String> = Vec::new();
        for t in &self.tags {
            parts.push(format!("tag {t}"));
        }
        if !self.categories.is_empty() {
            parts.push(format!("category {}", self.categories.join(" or ")));
        }
        if !self.accounts.is_empty() {
            parts.push(format!("account {}", self.accounts.join(" or ")));
        }
        if let Some(p) = self.payee_contains.as_deref().filter(|p| !p.trim().is_empty()) {
            parts.push(format!("payee ~ {p:?}"));
        }
        match (self.from, self.to) {
            (Some(f), Some(t)) => parts.push(format!("{f} to {t}")),
            (Some(f), None) => parts.push(format!("from {f}")),
            (None, Some(t)) => parts.push(format!("through {t}")),
            (None, None) => {}
        }
        parts.join(" · ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::index::LedgerIndex;
    use crate::models::transaction::{Posting, Transaction};
    use rust_decimal_macros::dec;
    use uuid::Uuid;

    fn sample_index() -> LedgerIndex {
        let mk = |date: &str, payee: &str, acct: &str, tag: Option<&str>| {
            let mut tags = Vec::new();
            if let Some(t) = tag {
                tags.push(t.to_string());
            }
            (
                Transaction {
                    id: Uuid::new_v4(),
                    date: NaiveDate::parse_from_str(date, "%Y-%m-%d").unwrap(),
                    payee: payee.to_string(),
                    description: None,
                    reviewed: true,
                    reviewed_by: None,
                    transfer_pair: None,
                    reimburses: None,
                    import_source: None,
                    import_file: None,
                    import_line: None,
                    import_batch: None,
                    auto_categorized: false,
                    notes: None,
                    journal_file: "test.journal".to_string(),
                    journal_line: 1,
                    postings: vec![
                        Posting {
                            account: acct.to_string(),
                            amount: dec!(10.00),
                            currency: "USD".into(),
                            tags: tags.clone(),
                            balance_assertion: None,
                        },
                        Posting {
                            account: "liabilities:amex:joint".to_string(),
                            amount: dec!(-10.00),
                            currency: "USD".into(),
                            tags,
                            balance_assertion: None,
                        },
                    ],
                },
                Vec::new(),
            )
        };
        LedgerIndex::build(
            &[],
            vec![
                mk("2026-01-10", "ZÜRICH Cafe", "expenses:food:dining", Some("trip:x")),
                mk("2026-01-15", "Bank Fee", "expenses:bank_fees%", None),
                mk("2026-01-20", "Bank Fee X", "expenses:bankXfees123", None),
            ],
        )
        .unwrap()
    }

    #[test]
    fn everything_matches_all_transactions() {
        let idx = sample_index();
        let s = Scope::default();
        assert!(s.is_everything());
        assert_eq!(s.describe(), "");
        assert_eq!(idx.get_transactions_in_scope(&s).len(), 3);
    }

    #[test]
    fn tag_and_account_tree_filter_in_index() {
        let idx = sample_index();
        let s = Scope {
            tags: vec!["trip:x".into()],
            accounts: vec!["liabilities:amex".into()],
            ..Scope::default()
        };
        let hits = idx.get_transactions_in_scope(&s);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].payee, "ZÜRICH Cafe");
    }

    #[test]
    fn categories_and_accounts_are_two_any_of_lists_anded() {
        let idx = sample_index();
        let s = Scope {
            categories: vec!["expenses:food".into(), "expenses:gas".into()],
            accounts: vec!["liabilities:amex".into()],
            ..Scope::default()
        };
        assert!(!s.is_everything());
        assert_eq!(s.describe(), "category expenses:food or expenses:gas · account liabilities:amex");
        assert_eq!(idx.get_transactions_in_scope(&s).len(), 1);
        let bad = Scope { categories: vec!["expenses: food".into()], ..Scope::default() };
        assert!(bad.validate().is_err());
    }

    #[test]
    fn special_characters_in_account_name_are_literal() {
        let idx = sample_index();
        let s = Scope {
            categories: vec!["expenses:bank_fees%".into()],
            ..Scope::default()
        };
        let hits = idx.get_transactions_in_scope(&s);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].payee, "Bank Fee");
    }

    #[test]
    fn payee_filter_is_unicode_case_insensitive() {
        let idx = sample_index();
        let s = Scope {
            payee_contains: Some("zürich".into()),
            ..Scope::default()
        };
        let hits = idx.get_transactions_in_scope(&s);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].payee, "ZÜRICH Cafe");
    }

    #[test]
    fn validate_rejects_a_bad_tag_and_an_inverted_range() {
        assert!(Scope::tag("no-colon").validate().is_err());
        let d = |s: &str| NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap();
        let s = Scope { from: Some(d("2026-02-01")), to: Some(d("2026-01-01")), ..Scope::default() };
        assert!(s.validate().is_err());
        assert!(Scope::tag("trip:x").validate().is_ok());
    }
}
