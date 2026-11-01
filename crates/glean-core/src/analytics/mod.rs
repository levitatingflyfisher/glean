pub mod envelopes;
pub mod five_numbers;
pub mod reports;
pub mod tbb;
pub mod tithing;

// ── Shared month-key helpers ──────────────────────────────────────────────
// These used to be duplicated across envelopes.rs, tbb.rs, and reports.rs.
// A single definition keeps validation rules (e.g. rejecting month-00)
// consistent automatically.

/// Parse "YYYY-MM" → (year, month). Returns None on malformed input or an
/// out-of-range month. Accepts both zero-padded ("2026-04") and unpadded
/// ("2026-4") months for lenient caller input.
pub(crate) fn parse_month_key(s: &str) -> Option<(i32, u32)> {
    let mut parts = s.split('-');
    let y: i32 = parts.next()?.parse().ok()?;
    let m: u32 = parts.next()?.parse().ok()?;
    if parts.next().is_some() || !(1..=12).contains(&m) {
        return None;
    }
    Some((y, m))
}

/// Next calendar month, wrapping December → next January.
pub(crate) fn next_month(year: i32, month: u32) -> (i32, u32) {
    if month == 12 { (year + 1, 1) } else { (year, month + 1) }
}

/// Previous calendar month, wrapping at January → December of prior year.
pub(crate) fn prev_month(year: i32, month: u32) -> (i32, u32) {
    if month == 1 { (year - 1, 12) } else { (year, month - 1) }
}

/// "YYYY-MM" key string (always zero-padded).
pub(crate) fn format_month_key(year: i32, month: u32) -> String {
    format!("{year}-{month:02}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prev_month_wraps_january_to_december_previous_year() {
        assert_eq!(prev_month(2026, 1), (2025, 12));
        assert_eq!(prev_month(2026, 2), (2026, 1));
        assert_eq!(prev_month(2026, 12), (2026, 11));
    }

    #[test]
    fn parse_month_key_valid_and_invalid() {
        assert_eq!(parse_month_key("2026-04"), Some((2026, 4)));
        assert_eq!(parse_month_key("2026-12"), Some((2026, 12)));
        assert_eq!(parse_month_key("2026-13"), None);
        assert_eq!(parse_month_key("2026-00"), None);
        assert_eq!(parse_month_key("2026-4-extra"), None);
        assert_eq!(parse_month_key("not-a-month"), None);
    }
}
