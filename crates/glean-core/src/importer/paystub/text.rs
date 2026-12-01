//! Small text tools the paystub parsers share: words with their columns,
//! money, dates, and "which header column does this number sit under".

use chrono::NaiveDate;
use regex::Regex;
use rust_decimal::Decimal;
use std::str::FromStr;
use std::sync::OnceLock;

/// A run of non-space characters and where it sits on the line (char columns).
#[derive(Debug, Clone, PartialEq)]
pub struct Word<'a> {
    pub start: usize,
    /// One past the last char.
    pub end:   usize,
    pub text:  &'a str,
}

/// Every whitespace-separated word of `line` with its char columns.
pub fn words(line: &str) -> Vec<Word<'_>> {
    let mut out = Vec::new();
    let mut start: Option<(usize, usize)> = None; // (char col, byte idx)
    let mut col = 0usize;
    for (bi, ch) in line.char_indices() {
        if ch.is_whitespace() {
            if let Some((sc, sb)) = start.take() {
                out.push(Word { start: sc, end: col, text: &line[sb..bi] });
            }
        } else if start.is_none() {
            start = Some((col, bi));
        }
        col += 1;
    }
    if let Some((sc, sb)) = start {
        out.push(Word { start: sc, end: col, text: &line[sb..] });
    }
    out
}

/// Words grouped into runs: words separated by at most two spaces belong to
/// one run, so a printed label ("Colorado Paid Family and Medical Leave -
/// Employee") stays whole while table columns, set apart by wide gaps, split.
pub fn runs(line: &str) -> Vec<Word<'_>> {
    let ws = words(line);
    let mut out: Vec<Word<'_>> = Vec::new();
    // Byte offsets of each word, to slice the run's text from the line.
    let mut byte_starts = Vec::with_capacity(ws.len());
    {
        let mut it = line.char_indices().map(|(b, _)| b).chain(std::iter::once(line.len()));
        let offsets: Vec<usize> = (&mut it).collect();
        for w in &ws {
            byte_starts.push((offsets[w.start], offsets[w.end]));
        }
    }
    let mut cur: Option<(usize, usize, usize, usize)> = None; // (start col, end col, start byte, end byte)
    for (w, (sb, eb)) in ws.iter().zip(byte_starts) {
        match cur {
            Some((sc, ec, csb, _)) if w.start - ec <= 2 => cur = Some((sc, w.end, csb, eb)),
            Some((sc, ec, csb, ceb)) => {
                out.push(Word { start: sc, end: ec, text: &line[csb..ceb] });
                cur = Some((w.start, w.end, sb, eb));
            }
            None => cur = Some((w.start, w.end, sb, eb)),
        }
    }
    if let Some((sc, ec, csb, ceb)) = cur {
        out.push(Word { start: sc, end: ec, text: &line[csb..ceb] });
    }
    out
}

/// The part of `line` from char column `from` up to (not including) `to`.
pub fn slice_cols(line: &str, from: usize, to: usize) -> &str {
    let mut start_b = line.len();
    let mut end_b = line.len();
    for (col, (b, _)) in line.char_indices().enumerate() {
        if col == from { start_b = b; }
        if col == to { end_b = b; break; }
    }
    if start_b > end_b { return ""; }
    &line[start_b..end_b]
}

/// `line` with every char from column `from` on replaced by spaces, so a
/// pane split keeps the columns of what is left unchanged.
pub fn blank_from(line: &str, from: usize) -> String {
    line.chars().enumerate().map(|(i, c)| if i >= from { ' ' } else { c }).collect()
}

/// `line` with every char before column `to` replaced by spaces.
pub fn blank_before(line: &str, to: usize) -> String {
    line.chars().enumerate().map(|(i, c)| if i < to { ' ' } else { c }).collect()
}

fn money_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^(-)?\$(-)?([0-9][0-9,]*\.[0-9]{2})$").expect("static regex"))
}

fn bare_number_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^(-)?([0-9][0-9,]*\.[0-9]{2})(-)?$").expect("static regex"))
}

/// A dollar amount as Rippling prints it: `$1,234.56`, `-$1.00`, `$-1.00`. // made-up amount
pub fn dollar(s: &str) -> Option<Decimal> {
    let c = money_re().captures(s)?;
    let v = Decimal::from_str(&c[3].replace(',', "")).ok()?;
    Some(if c.get(1).is_some() || c.get(2).is_some() { -v } else { v })
}

/// A bare amount as ADP and Rippling print it: `1,234.56`, `-1.00`, `1.00-`. // made-up amount
pub fn bare_amount(s: &str) -> Option<Decimal> {
    let c = bare_number_re().captures(s)?;
    let v = Decimal::from_str(&c[2].replace(',', "")).ok()?;
    Some(if c.get(1).is_some() || c.get(3).is_some() { -v } else { v })
}

fn date_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\b(\d{1,2})/(\d{1,2})/(\d{4})\b").expect("static regex"))
}

/// Every `M/D/YYYY` date in `s`, in order.
pub fn dates(s: &str) -> Vec<NaiveDate> {
    date_re()
        .captures_iter(s)
        .filter_map(|c| {
            NaiveDate::from_ymd_opt(c[3].parse().ok()?, c[1].parse().ok()?, c[2].parse().ok()?)
        })
        .collect()
}

/// The right edge of each header phrase on `line`, found left to right — a
/// phrase that repeats (two `YEAR-TO-DATE` columns) is found once per mention.
/// `None` if any phrase is missing.
pub fn header_ends(line: &str, phrases: &[&str]) -> Option<Vec<usize>> {
    let mut out = Vec::with_capacity(phrases.len());
    let mut from_byte = 0usize;
    for p in phrases {
        let i = line[from_byte..].find(p)? + from_byte;
        let end_byte = i + p.len();
        out.push(line[..end_byte].chars().count());
        from_byte = end_byte;
    }
    Some(out)
}

/// Index of the header column whose right edge is nearest `end` — amounts
/// are right-aligned under their header, so this places a lone YTD figure in
/// the YTD column instead of mistaking it for this period's.
pub fn nearest_column(end: usize, column_ends: &[usize]) -> Option<usize> {
    column_ends
        .iter()
        .enumerate()
        .min_by_key(|(_, &c)| (c as i64 - end as i64).abs())
        .map(|(i, _)| i)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rust_decimal_macros::dec;

    #[test]
    fn runs_keep_single_spaced_labels_whole() {
        let r: Vec<&str> = runs("    Federal Income Tax        $1.00      $2.00").iter().map(|w| w.text).collect();
        assert_eq!(r, ["Federal Income Tax", "$1.00", "$2.00"]);
        let r = runs("  Leave - Employee   $3.00");
        assert_eq!(r[0].text, "Leave - Employee");
        assert_eq!(r[0].start, 2);
    }

    #[test]
    fn money_forms() {
        assert_eq!(dollar("$1,234.56"), Some(dec!(1234.56))); // made-up amount
        assert_eq!(dollar("-$1.00"), Some(dec!(-1.00)));
        assert_eq!(dollar("$-1.00"), Some(dec!(-1.00)));
        assert_eq!(dollar("80.00"), None);
        assert_eq!(bare_amount("1,500.00"), Some(dec!(1500.00)));
        assert_eq!(bare_amount("12.00-"), Some(dec!(-12.00))); // made-up amount
        assert_eq!(bare_amount("0000000000000001"), None);
        assert_eq!(bare_amount("01/02/2025"), None);
    }

    #[test]
    fn dates_in_order() {
        let d = dates("x 7/11/2026 - 7/24/2026 y 07/31/2026");
        assert_eq!(d.len(), 3);
        assert_eq!(d[2], NaiveDate::from_ymd_opt(2026, 7, 31).unwrap());
    }

    #[test]
    fn repeated_header_phrases_are_found_in_turn() {
        let line = "   DESC    TAXABLE GROSS    YEAR-TO-DATE    TAX WH    YEAR-TO-DATE";
        let ends = header_ends(line, &["TAXABLE GROSS", "YEAR-TO-DATE", "TAX WH", "YEAR-TO-DATE"]).unwrap();
        assert!(ends.windows(2).all(|w| w[0] < w[1]));
        assert_eq!(nearest_column(ends[3] + 1, &ends), Some(3));
    }

    #[test]
    fn slicing_by_columns() {
        assert_eq!(slice_cols("abcdef", 1, 3), "bc");
        assert_eq!(slice_cols("abc", 1, 10), "bc");
        assert_eq!(blank_from("abcdef", 3), "abc   ");
        assert_eq!(blank_before("abcdef", 3), "   def");
    }
}
