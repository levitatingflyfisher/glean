//! Shared CSV parsing primitives used by every per-institution parser.
//!
//! Historically each parser in this folder carried its own copy of a tiny
//! `fn col(...)` header-lookup helper plus inline `.replace(',', "")` logic
//! for amounts. That's three subtly-different bug surfaces for the same
//! three operations. This module is the single source of truth:
//!
//! - `find_col` — BOM-tolerant, trimmed header-name → column index lookup
//! - `parse_csv_date` — date-string → NaiveDate with row-numbered errors
//! - `parse_csv_amount` — strips `$`, commas, quotes, whitespace, and a
//!   leading UTF-8 BOM, then parses as `Decimal`
//! - `open_csv_reader` — opens a path as a `csv::Reader` with configurable
//!   header trimming and flexible-row tolerance, wrapping IO errors in
//!   `GleanError::CsvError`

use crate::error::{GleanError, Result};
use chrono::NaiveDate;
use rust_decimal::Decimal;
use std::{fs::File, path::Path, str::FromStr};

/// UTF-8 byte-order mark.
const BOM: char = '\u{FEFF}';

/// Look up a column by name. Tolerates a leading BOM in the header and
/// whitespace around individual column names. Returns `CsvError` if the
/// column is missing — the error message includes the file label so
/// callers don't need to format it themselves.
pub fn find_col(headers: &csv::StringRecord, name: &str, file: &str) -> Result<usize> {
    let target = name.trim_start_matches(BOM).trim();
    headers
        .iter()
        .position(|h| h.trim_start_matches(BOM).trim() == target)
        .ok_or_else(|| {
            GleanError::CsvError(format!("{file}: missing required column '{name}'"))
        })
}

/// Parse a date cell. `row_idx` is the 1-indexed row number you want to
/// appear in the error message (most callers pass `idx + 2` — header is
/// row 1, first data row is row 2).
pub fn parse_csv_date(s: &str, fmt: &str, row_idx: usize) -> Result<NaiveDate> {
    NaiveDate::parse_from_str(s.trim(), fmt).map_err(|_| {
        GleanError::CsvError(format!("row {row_idx}: invalid date: {s}"))
    })
}

/// Parse a monetary cell into `Decimal`.
///
/// Strips: a leading UTF-8 BOM, `$`, `,`, all ASCII whitespace, and
/// surrounding `"` quotes. Preserves a leading `-` and the decimal `.`.
/// Row index is 1-indexed for error messages.
pub fn parse_csv_amount(s: &str, row_idx: usize) -> Result<Decimal> {
    let trimmed = s.trim().trim_start_matches(BOM).trim_matches('"');
    let cleaned: String = trimmed
        .chars()
        .filter(|c| *c != '$' && *c != ',' && !c.is_whitespace())
        .collect();
    if cleaned.is_empty() {
        return Err(GleanError::CsvError(format!(
            "row {row_idx}: amount cell is empty"
        )));
    }
    Decimal::from_str(&cleaned).map_err(|_| {
        GleanError::CsvError(format!("row {row_idx}: invalid amount: {s}"))
    })
}

/// Open a CSV file at `path` with a preconfigured `csv::Reader`.
///
/// - `trim_headers`: when true, applies `csv::Trim::Headers` (individual
///   headers with leading/trailing whitespace are trimmed by the csv crate).
/// - `flexible`: when true, allows rows with varying field counts (some
///   exporters emit trailing-comma variability).
pub fn open_csv_reader(
    path: &Path,
    trim_headers: bool,
    flexible: bool,
) -> Result<csv::Reader<File>> {
    let file_str = path.to_string_lossy().to_string();
    let mut builder = csv::ReaderBuilder::new();
    builder.has_headers(true).flexible(flexible);
    if trim_headers {
        builder.trim(csv::Trim::Headers);
    }
    builder
        .from_path(path)
        .map_err(|e| GleanError::CsvError(format!("{file_str}: {e}")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use csv::StringRecord;
    use rust_decimal_macros::dec;

    #[test]
    fn parse_csv_amount_strips_dollar_and_commas() {
        assert_eq!(parse_csv_amount("$1,250.50", 2).unwrap(), dec!(1250.50));
        assert_eq!(parse_csv_amount("-$1,250.50", 2).unwrap(), dec!(-1250.50));
    }

    #[test]
    fn parse_csv_amount_strips_quotes_and_whitespace() {
        assert_eq!(parse_csv_amount("  \"45.50\" ", 2).unwrap(), dec!(45.50));
    }

    #[test]
    fn parse_csv_amount_strips_bom() {
        let bomed = format!("{BOM}100.00");
        assert_eq!(parse_csv_amount(&bomed, 2).unwrap(), dec!(100.00));
    }

    #[test]
    fn parse_csv_amount_empty_cell_errors() {
        let err = parse_csv_amount("", 5).unwrap_err();
        assert!(matches!(err, GleanError::CsvError(ref m) if m.contains("row 5")));
    }

    #[test]
    fn parse_csv_amount_nonsense_errors() {
        let err = parse_csv_amount("abc", 7).unwrap_err();
        match err {
            GleanError::CsvError(m) => assert!(m.contains("row 7") && m.contains("abc")),
            other => panic!("expected CsvError, got {other:?}"),
        }
    }

    #[test]
    fn find_col_basic() {
        let h = StringRecord::from(vec!["Date", "Amount", "Description"]);
        assert_eq!(find_col(&h, "Amount", "x.csv").unwrap(), 1);
    }

    #[test]
    fn find_col_tolerates_whitespace() {
        let h = StringRecord::from(vec![" Date ", " Amount ", " Description "]);
        assert_eq!(find_col(&h, "Amount", "x.csv").unwrap(), 1);
    }

    #[test]
    fn find_col_tolerates_bom_on_first_header() {
        let bom_date = format!("{BOM}Date");
        let h = StringRecord::from(vec![bom_date.as_str(), "Amount"]);
        assert_eq!(find_col(&h, "Date", "x.csv").unwrap(), 0);
    }

    #[test]
    fn find_col_missing_errors() {
        let h = StringRecord::from(vec!["Date", "Amount"]);
        let err = find_col(&h, "Nope", "x.csv").unwrap_err();
        assert!(matches!(err, GleanError::CsvError(ref m) if m.contains("Nope")));
    }

    #[test]
    fn parse_csv_date_happy() {
        assert_eq!(
            parse_csv_date("2026-03-15", "%Y-%m-%d", 2).unwrap(),
            NaiveDate::from_ymd_opt(2026, 3, 15).unwrap()
        );
    }

    #[test]
    fn parse_csv_date_bad_format_errors() {
        let err = parse_csv_date("not-a-date", "%Y-%m-%d", 3).unwrap_err();
        match err {
            GleanError::CsvError(m) => assert!(m.contains("row 3")),
            other => panic!("expected CsvError, got {other:?}"),
        }
    }
}
