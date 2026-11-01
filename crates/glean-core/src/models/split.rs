//! Split allocation model for multi-posting categorization.
//!
//! A `SplitAllocation` describes one leg of a transaction split — the user's
//! choice of category, the dollar amount going to that category, and any
//! per-posting tags. `GleanStore::split_transaction` takes a `Vec<SplitAllocation>`
//! and replaces a single `expenses:uncategorized` (or `income:uncategorized`)
//! offset posting with N category postings in the journal file.
//!
//! Sign convention:
//! - `amount` is always expressed as a positive Decimal on input.
//! - The store decides the sign when writing: expense splits stay positive,
//!   income splits are negated (credit convention — see hledger).

use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SplitAllocation {
    /// Target account for this split leg (e.g. `"expenses:food:groceries"`).
    pub account: String,
    /// Positive decimal amount allocated to `account`. The store preserves
    /// the original offset posting's sign when writing.
    pub amount:  Decimal,
    /// Optional `key:value` tags to emit as an inline comment on this
    /// specific posting line (`expenses:food  $10  ; kid:robin`).
    pub tags:    Vec<String>,
}
