pub mod basis;
pub mod buckets;
pub mod envelopes;
pub mod five_numbers;
pub mod insights;
pub mod pace;
pub mod reports;
pub mod safe_to_spend;
pub mod savings;
pub mod tbb;
pub mod tithing;

// ── Shared month-key helpers ──────────────────────────────────────────────
// These used to be duplicated across envelopes.rs, tbb.rs, and reports.rs.
// A single definition keeps validation rules (e.g. rejecting month-00)
// consistent automatically.

/// Parse "YYYY-MM" → (year, month). Returns None on malformed input, an
/// out-of-range month, or a year outside `store::FIRST_YEAR..=LAST_YEAR` —
/// outside that range chrono has no date and callers used to fall back to a
/// 1970 window. Accepts both zero-padded ("2026-04") and unpadded ("2026-4")
/// months for lenient caller input.
pub fn parse_month_key(s: &str) -> Option<(i32, u32)> {
    let mut parts = s.split('-');
    let y: i32 = parts.next()?.parse().ok()?;
    let m: u32 = parts.next()?.parse().ok()?;
    if parts.next().is_some() || !(1..=12).contains(&m) {
        return None;
    }
    if !(crate::validation::FIRST_YEAR..=crate::validation::LAST_YEAR).contains(&y) {
        return None;
    }
    Some((y, m))
}

/// Next calendar month, wrapping December -> next January.
pub fn next_month(year: i32, month: u32) -> (i32, u32) {
    if month == 12 { (year + 1, 1) } else { (year, month + 1) }
}

/// Previous calendar month, wrapping at January -> December of prior year.
pub fn prev_month(year: i32, month: u32) -> (i32, u32) {
    if month == 1 { (year - 1, 12) } else { (year, month - 1) }
}

/// "YYYY-MM" key string (always zero-padded).
pub fn format_month_key(year: i32, month: u32) -> String {
    format!("{year}-{month:02}")
}

/// Flip the sign of a figure that is stored under hledger's credit convention
/// and reported positive — without minting a negative zero.
///
/// Report `A:A-MONEY-2` (≡ `C:C-15`): `rust_decimal`'s `Neg` flips the sign flag
/// unconditionally, so `-Decimal::ZERO` answers true to `is_sign_negative()` and
/// renders `-0`. A month with no income printed `Income  -0`, serialised
/// `"income": "-0"`, and rendered `$-0.00` on the TUI dashboard — a form
/// `fmt_usd`'s sign test cannot catch, because `-0 < 0` is false. The numbers
/// derived from it were right all along (`is_zero()` is true for `-0`); what is
/// wrong is the value a consumer doing exact decimal comparison reads back.
///
/// Per standing-decisions A6 this is normalised **at the call sites only**. The
/// negative zero is faithful `rust_decimal` behaviour and other call sites
/// depend on the port matching it, so nothing in `money` / `rust_decimal`
/// handling changes.
pub(crate) fn negate(d: rust_decimal::Decimal) -> rust_decimal::Decimal {
    if d.is_zero() { rust_decimal::Decimal::ZERO } else { -d }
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
        assert_eq!(parse_month_key("300000-01"), None, "no 1970 fallback downstream");
        assert_eq!(parse_month_key("1899-12"), None);
        assert_eq!(parse_month_key("9999-12"), Some((9999, 12)));
    }
}
