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
}

impl Transaction {
    /// Shared search predicate used by every surface (GUI/TUI/CLI) so they
    /// filter identically. Case-insensitive substring match against the
    /// payee, any posting account, any posting amount, or any tag. An empty
    /// query matches everything.
    pub fn matches_query(&self, query: &str) -> bool {
        let q = query.trim().to_lowercase();
        if q.is_empty() {
            return true;
        }
        if self.payee.to_lowercase().contains(&q) {
            return true;
        }
        self.postings.iter().any(|p| {
            p.account.to_lowercase().contains(&q)
                || p.amount.to_string().contains(&q)
                || p.tags.iter().any(|t| t.to_lowercase().contains(&q))
        })
    }
}
