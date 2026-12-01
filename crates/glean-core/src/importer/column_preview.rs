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
/// A starting `[[import.custom_parser]]` for a CSV glean did not recognize,
/// guessed from its header row and first data row: the date, payee and
/// amount (or debit + credit) columns, a date format that parses the sample,
/// and a slug from the file name. Guesses, to be checked — never written to
/// config by glean itself.
pub fn suggest_custom_parser(preview: &CsvStructuralPreview, file_stem: &str) -> CustomParserConfig {
    let slug = slugify(file_stem);
    let debit  = suggest_column(&preview.headers, &["debit", "withdrawal", "money out", "outflow"]);
    let credit = suggest_column(&preview.headers, &["credit", "deposit", "money in", "inflow"]);
    let (amount_column, debit_column, credit_column) = match (&preview.suggested_amount_column, debit, credit) {
        (Some(a), _, _) => (Some(a.clone()), None, None),
        (None, Some(d), Some(c)) => (None, Some(d), Some(c)),
        (None, _, _) => (Some("<amount column>".to_string()), None, None),
    };
    let date_column = preview.suggested_date_column.clone().unwrap_or_else(|| "<date column>".into());
    let payee_column = preview.suggested_payee_column.clone().unwrap_or_else(|| "<payee column>".into());
    let date_format = preview.headers.iter().position(|h| *h == date_column)
        .and_then(|i| preview.sample_rows.first().and_then(|r| r.get(i)))
        .and_then(|cell| guess_date_format(cell.trim()))
        .unwrap_or("%m/%d/%Y")
        .to_string();
    let header_contains = [Some(&date_column), Some(&payee_column), amount_column.as_ref(),
                           debit_column.as_ref(), credit_column.as_ref()]
        .into_iter().flatten()
        .filter(|h| preview.headers.contains(h))
        .cloned()
        .collect();
    CustomParserConfig {
        display_name: file_stem.to_string(),
        account: format!("assets:checking:{slug}"),
        slug,
        filename_pattern: None,
        header_contains,
        date_column,
        date_format,
        amount_column,
        debit_column,
        credit_column,
        payee_column,
        description_column: None,
        sign_convention: "bank_positive_inflow".to_string(),
        currency: None,
        skip_rows: 0,
    }
}

/// `cfg` as the TOML block a user pastes into glean.toml, headed
/// `[[import.custom_parser]]`. Serialized, never `format!`ed: header names
/// come from the statement, so quoting is the serializer's job.
pub fn custom_parser_toml_block(cfg: &CustomParserConfig) -> String {
    #[derive(serde::Serialize)]
    struct Import<'a> { custom_parser: [&'a CustomParserConfig; 1] }
    #[derive(serde::Serialize)]
    struct Doc<'a> { import: Import<'a> }
    toml::to_string(&Doc { import: Import { custom_parser: [cfg] } })
        .unwrap_or_else(|e| format!("# could not render the block: {e}\n"))
}

fn slugify(stem: &str) -> String {
    let mut out = String::new();
    for c in stem.chars() {
        if c.is_ascii_alphanumeric() { out.push(c.to_ascii_lowercase()); }
        else if !out.ends_with('-') && !out.is_empty() { out.push('-'); }
    }
    let out = out.trim_end_matches('-').to_string();
    if out.is_empty() { "my-bank".to_string() } else { out }
}

fn guess_date_format(cell: &str) -> Option<&'static str> {
    ["%m/%d/%Y", "%Y-%m-%d", "%m/%d/%y", "%d/%m/%Y", "%Y/%m/%d", "%m-%d-%Y"]
        .into_iter()
        .find(|f| chrono::NaiveDate::parse_from_str(cell, f).is_ok())
}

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

    fn preview_of(headers: &[&str], row: &[&str]) -> CsvStructuralPreview {
        let headers = h(headers);
        CsvStructuralPreview {
            suggested_date_column: suggest_column(&headers, &["date", "txn date"]),
            suggested_amount_column: suggest_column(&headers, &["amount"]),
            suggested_payee_column: suggest_column(&headers, &["description", "memo"]),
            headers,
            sample_rows: vec![row.iter().map(|s| s.to_string()).collect()],
            total_rows: 1,
            detected_custom_slug: None,
        }
    }

    #[test]
    fn suggests_debit_credit_and_a_date_format_that_parses() {
        let p = preview_of(&["Txn Date", "Memo", "Withdrawal", "Deposit", "Running Bal"],
                           &["03/01/2026", "PAYROLL", "", "5000.00", "5000.00"]);
        let cfg = suggest_custom_parser(&p, "MyCU Export 2026");
        assert_eq!(cfg.slug, "mycu-export-2026");
        assert_eq!(cfg.date_column, "Txn Date");
        assert_eq!(cfg.date_format, "%m/%d/%Y");
        assert_eq!(cfg.payee_column, "Memo");
        assert_eq!(cfg.debit_column.as_deref(), Some("Withdrawal"));
        assert_eq!(cfg.credit_column.as_deref(), Some("Deposit"));
        assert!(cfg.amount_column.is_none());
        cfg.validate().unwrap();
    }

    #[test]
    fn the_block_quotes_hostile_header_names_and_reparses() {
        let p = preview_of(&["Date", "Description \"x\"\n]", "Amount"],
                           &["2026-03-01", "x", "1.00"]);
        let cfg = suggest_custom_parser(&p, "bank");
        let block = custom_parser_toml_block(&cfg);
        assert!(block.contains("[[import.custom_parser]]"), "{block}");
        let back: crate::models::config::GleanConfig = toml::from_str(&block).unwrap();
        assert_eq!(back.import.custom_parsers[0], cfg, "round-trips exactly");
        assert_eq!(cfg.date_format, "%Y-%m-%d");
    }
}
