pub use glean_domain::models::budget_ledger::*;

use crate::error::Result;
use crate::models::config::EnvelopeConfig;
use std::path::Path;

/// Load `budget.toml` from `journal_dir` if present, merging any legacy
/// `[envelope_allocations]` from `glean.toml` as a read-only fallback
/// (`budget.toml` values win on conflict).
pub fn load_with_legacy_fallback(
    journal_dir: &Path,
    legacy: &EnvelopeConfig,
) -> Result<BudgetLedger> {
    let path = BudgetLedger::path(journal_dir);
    let text = if path.exists() {
        Some(std::fs::read_to_string(&path)?)
    } else {
        None
    };
    BudgetLedger::from_str_with_legacy_fallback(text.as_deref(), legacy)
}
