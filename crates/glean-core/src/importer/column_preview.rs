//! Structural preview of an arbitrary CSV: returns headers, a few sample
//! rows, naive role suggestions (date/amount/payee), and — if applicable —
//! the slug of any existing custom parser that already matches.
//!
//! This is the GUI's starting point for column-mapping: we need the user to
//! see the headers and first rows so they can pick which column is what.

use crate::{
    error::{GleanError, Result},
    importer::detector::{detect_custom_by_filename, detect_custom_institution},
    models::config::CustomParserConfig,
};
use std::path::Path;

/// Structural preview returned to the GUI for a CSV that didn't auto-detect.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct CsvStructuralPreview {
    pub headers: Vec<String>,
    /// First 5 (or fewer) data rows, each as a cells vector aligned to `headers`.
    pub sample_rows: Vec<Vec<String>>,
    pub total_rows: usize,
    pub suggested_date_column:   Option<String>,
    pub suggested_amount_column: Option<String>,
    pub suggested_payee_column:  Option<String>,
    /// Slug of an existing custom parser that already matches this CSV, if any.
    pub detected_custom_slug:    Option<String>,
}

pub fn preview_csv(path: &Path, custom_parsers: &[CustomParserConfig]) -> Result<CsvStructuralPreview> {
    let mut rdr = csv::ReaderBuilder::new()
        .has_headers(true)
        .flexible(true)
        .from_path(path)
        .map_err(|e| GleanError::CsvError(e.to_string()))?;

    let headers: Vec<String> = rdr.headers()
        .map_err(|e| GleanError::CsvError(e.to_string()))?
        .iter()
        .map(|s| s.trim().to_string())
        .collect();

    let mut sample_rows = Vec::with_capacity(5);
    let mut total_rows = 0usize;
    for result in rdr.records() {
        let row = result.map_err(|e| GleanError::CsvError(e.to_string()))?;
        total_rows += 1;
        if sample_rows.len() < 5 {
            sample_rows.push(row.iter().map(|c| c.to_string()).collect());
        }
    }

    let suggested_date_column   = suggest_column(&headers, &[
        "transaction date", "posting date", "posted date", "post date",
        "date", "trans date", "trans. date", "run date",
    ]);
    let suggested_amount_column = suggest_column(&headers, &[
        "amount", "posted amount", "transaction amount", "amount ($)", "net total",
    ]);
    let suggested_payee_column  = suggest_column(&headers, &[
        "description", "payee", "merchant", "memo", "details", "note",
    ]);

    let detected_custom_slug = detect_custom_by_filename(path, custom_parsers)
        .or_else(|| detect_custom_institution(&headers, custom_parsers));

    Ok(CsvStructuralPreview {
        headers,
        sample_rows,
        total_rows,
        suggested_date_column,
        suggested_amount_column,
        suggested_payee_column,
        detected_custom_slug,
    })
}

/// Pick the first header whose lowercased form equals or contains one of the
/// suggested names. Preference order matches the `suggestions` slice.
fn suggest_column(headers: &[String], suggestions: &[&str]) -> Option<String> {
    // 1) exact lowercase match
    for needle in suggestions {
        for h in headers {
            if h.to_lowercase() == *needle { return Some(h.clone()); }
        }
    }
    // 2) contains match
    for needle in suggestions {
        for h in headers {
            if h.to_lowercase().contains(needle) { return Some(h.clone()); }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn h(s: &[&str]) -> Vec<String> { s.iter().map(|x| x.to_string()).collect() }

    #[test]
    fn suggests_amount_from_posted_amount() {
        let hs = h(&["Transaction Date", "Description", "Posted Amount"]);
        assert_eq!(suggest_column(&hs, &["amount", "posted amount"]),
                   Some("Posted Amount".to_string()));
    }

    #[test]
    fn suggests_date_from_trans_date() {
        let hs = h(&["Trans. Date", "Description", "Amount"]);
        assert_eq!(suggest_column(&hs, &["transaction date", "date", "trans. date"]),
                   Some("Trans. Date".to_string()));
    }

    #[test]
    fn suggests_none_when_no_match() {
        let hs = h(&["Foo", "Bar"]);
        assert_eq!(suggest_column(&hs, &["amount", "date"]), None);
    }
}
