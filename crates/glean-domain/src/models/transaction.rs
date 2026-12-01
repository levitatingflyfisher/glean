use chrono::NaiveDate;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Transaction {
    pub id: Uuid,
    pub date: NaiveDate,
    pub payee: String,
    pub description: Option<String>,
    pub reviewed: bool,
    pub reviewed_by: Option<String>,
    pub transfer_pair: Option<Uuid>,
    pub reimburses: Option<Uuid>,
    pub import_source: Option<String>,
    pub import_file: Option<String>,
    pub import_line: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub import_batch: Option<String>,
    pub auto_categorized: bool,
    pub notes: Option<String>,
    pub journal_file: String,
    pub journal_line: u32,
    pub postings: Vec<Posting>,
}

/// A single posting (one leg of a double-entry transaction).
/// Tags are stored as free-form strings; no separate PostingTag type is needed.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Posting {
    pub account: String,
    pub amount: Decimal,
    pub currency: String,
    pub tags: Vec<String>,
    /// Native hledger balance assertion (`= <amount>` or `== <amount>`), if present.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub balance_assertion: Option<Decimal>,
}

impl Transaction {
    /// The net of this transaction's legs on `account` — what it changed that
    /// one account by. The import preview reads a row this way, from the
    /// statement's own account; lists read it household-wide with
    /// [`crate::household::HouseholdAmount`]. The two agree except for a
    /// transfer, which moves one account but not the household.
    pub fn amount_on(&self, account: &str) -> Decimal {
        self.postings.iter().filter(|p| p.account == account).map(|p| p.amount).sum()
    }

    /// The household-side reading - see [`crate::household`].
    pub fn household(&self) -> crate::household::HouseholdAmount {
        crate::household::HouseholdAmount::of(self)
    }

    /// Canonical category leg for single-line recategorize across CLI, TUI, and desktop:
    /// prefers the first `expenses:` or `income:` posting, falling back to the first posting.
    pub fn primary_category_leg(&self) -> Option<&Posting> {
        self.postings
            .iter()
            .find(|p| p.account.starts_with("expenses:") || p.account.starts_with("income:"))
            .or_else(|| self.postings.first())
    }

    /// Shared search predicate used by every surface (GUI/TUI/CLI) so they
    /// filter identically. Case-insensitive substring match against the
    /// payee, the note (`glean-notes`), any posting account, any posting
    /// amount, or any tag. Folding is Rust's Unicode `to_lowercase` — the
    /// `glean_fold` the scope's payee filter uses — so "zürich" finds
    /// "ZÜRICH"; accents still matter. An empty query matches everything.
    pub fn matches_query(&self, query: &str) -> bool {
        let q = query.trim().to_lowercase();
        if q.is_empty() {
            return true;
        }
        if self.payee.to_lowercase().contains(&q) {
            return true;
        }
        if self.notes.as_deref().is_some_and(|n| n.to_lowercase().contains(&q)) {
            return true;
        }
        self.postings.iter().any(|p| {
            p.account.to_lowercase().contains(&q)
                || p.amount.to_string().contains(&q)
                || p.tags.iter().any(|t| t.to_lowercase().contains(&q))
        })
    }
}
