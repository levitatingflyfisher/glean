//! Pure domain constants, validators, and journal text formatters shared
//! across native (`glean-core`, `glean-cli`, `glean-app`) and `wasm32`
//! (`glean-wasm`) targets with zero filesystem or OS dependencies.

use crate::error::{GleanError, Result};
use rust_decimal::Decimal;

/// Earliest valid ledger year accepted by Glean.
pub const FIRST_YEAR: i32 = 1900;
/// Latest valid ledger year accepted by Glean.
pub const LAST_YEAR: i32 = 9999;

/// Default disk budget for `.glean/undo/` history in MiB.
pub const DEFAULT_UNDO_BUDGET_MB: u64 = 50;

/// Refuse a year outside [`FIRST_YEAR`]..=[`LAST_YEAR`].
pub fn validate_year(year: i32) -> Result<()> {
    if (FIRST_YEAR..=LAST_YEAR).contains(&year) {
        Ok(())
    } else {
        Err(GleanError::ValidationError(format!(
            "The year must be between {FIRST_YEAR} and {LAST_YEAR}, got {year} - \
             step back to a real year with the period arrows (or pass --year YYYY)."
        )))
    }
}

/// Refuse a "YYYY-MM" month key that is malformed or whose year is outside
/// [`FIRST_YEAR`]..=[`LAST_YEAR`].
pub fn validate_month_key(month: &str) -> Result<()> {
    let mut parts = month.split('-');
    let (Some(y), Some(m), None) = (parts.next(), parts.next(), parts.next()) else {
        return Err(GleanError::ValidationError(format!(
            "Invalid month {month:?} - expected YYYY-MM, e.g. 2026-03"
        )));
    };
    let (Ok(y), Ok(m)) = (y.parse::<i64>(), m.parse::<u32>()) else {
        return Err(GleanError::ValidationError(format!(
            "Invalid month {month:?} - expected YYYY-MM, e.g. 2026-03"
        )));
    };
    if !(1..=12).contains(&m) {
        return Err(GleanError::ValidationError(format!(
            "Invalid month {month:?} - the month must be 01 to 12"
        )));
    }
    validate_year(i32::try_from(y).unwrap_or(i32::MAX))
}

/// Validate a posting/scope `key:value` tag against hledger delimiter rules.
pub fn validate_tag(tag: &str) -> Result<()> {
    let trimmed = tag.trim();
    if trimmed.is_empty() {
        return Err(GleanError::ValidationError("Tag cannot be empty".into()));
    }
    let colon_count = trimmed.matches(':').count();
    if colon_count != 1 {
        return Err(GleanError::ValidationError(format!(
            "Tag must contain exactly one ':' separator: {tag:?}"
        )));
    }
    let (key, value) = trimmed.split_once(':').unwrap();
    if key.is_empty() || value.is_empty() {
        return Err(GleanError::ValidationError(format!(
            "Tag key and value must both be non-empty: {tag:?}"
        )));
    }
    if key.chars().any(|c| c.is_whitespace()) || value.chars().any(|c| c.is_whitespace()) {
        return Err(GleanError::ValidationError(format!(
            "Tag must not contain whitespace in key or value: {tag:?}"
        )));
    }
    if trimmed.contains(';') || trimmed.contains(',') {
        return Err(GleanError::ValidationError(format!(
            "Tag must not contain ';' or ',' (hledger delimiters): {tag:?}"
        )));
    }
    Ok(())
}

/// Strip control characters (newlines, CR, tabs, other C0) before writing into
/// plain-text `.journal` files to prevent journal injection.
pub fn sanitize_journal_text(s: &str) -> String {
    s.chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect()
}

/// Sanitize a transaction payee for a header line (strip control characters and
/// replace `;` with `,` so it cannot start an hledger comment/tag).
pub fn journal_payee(s: &str) -> String {
    sanitize_journal_text(s).replace(';', ",")
}

/// Format a `Decimal` as an hledger-style dollar amount:
/// negative -> `-$X.YZ`, non-negative -> `$X.YZ`, rounded to 2dp with no `-$0.00`.
pub fn format_amount(amount: Decimal) -> String {
    let rounded = amount.round_dp(2);
    if rounded.is_sign_negative() && !rounded.is_zero() {
        format!("-${}", -rounded)
    } else {
        format!("${}", rounded.abs())
    }
}
