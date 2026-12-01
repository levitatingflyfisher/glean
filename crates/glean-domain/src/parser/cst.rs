//! Lossless, span-preserving Concrete Syntax Tree (CST) for hledger journals.
//!
//! One canonical grammar shared by the journal parser, in-place rewriter,
//! refiler, and import-batch stripper. Every transaction, header flag,
//! metadata comment, posting, balance assertion, and voided block carries exact
//! byte spans and original line endings so edits emit minimal byte-range
//! splices without disturbing untouched lines or CRLF/LF endings.

use crate::error::{GleanError, Result};
use crate::models::transaction::{Posting, Transaction};
use crate::parser::metadata::{parse_glean_comment, parse_posting_tags, GleanMeta};
use chrono::NaiveDate;
use rust_decimal::Decimal;
use std::collections::HashMap;
use std::ops::Range;
use std::str::FromStr;
use uuid::Uuid;

/// Prefix of the comment line placed directly above a voided transaction block.
pub const VOID_MARKER: &str = "; glean-void:";

/// One physical line in the source text with exact byte ranges.
#[derive(Debug, Clone)]
pub struct RawLine<'a> {
    pub line_num: u32,
    pub full_span: Range<usize>,
    pub text_span: Range<usize>,
    pub text: &'a str,
    pub eol: &'a str,
}

/// Split `source` into lossless physical lines preserving exact byte spans and EOLs.
pub fn split_raw_lines(source: &str) -> Vec<RawLine<'_>> {
    let mut lines = Vec::new();
    let bytes = source.as_bytes();
    let mut start = 0usize;
    let mut line_num = 1u32;

    while start < bytes.len() {
        let mut end = start;
        while end < bytes.len() && bytes[end] != b'\n' {
            end += 1;
        }
        let has_lf = end < bytes.len() && bytes[end] == b'\n';
        let full_end = if has_lf { end + 1 } else { end };
        let text_end = if end > start && bytes[end - 1] == b'\r' {
            end - 1
        } else {
            end
        };
        lines.push(RawLine {
            line_num,
            full_span: start..full_end,
            text_span: start..text_end,
            text: &source[start..text_end],
            eol: &source[text_end..full_end],
        });
        start = full_end;
        line_num += 1;
    }

    lines
}

/// Minimal byte-range replacement against a source buffer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextEdit {
    pub span: Range<usize>,
    pub replacement: String,
}

impl TextEdit {
    pub fn new(span: Range<usize>, replacement: impl Into<String>) -> Self {
        Self {
            span,
            replacement: replacement.into(),
        }
    }
}

/// Apply a set of non-overlapping byte-range edits to `source`, returning the
/// updated string. Edits may be passed in any order; overlapping spans return
/// an error rather than corrupting text.
pub fn apply_text_edits(source: &str, mut edits: Vec<TextEdit>) -> Result<String> {
    if edits.is_empty() {
        return Ok(source.to_string());
    }
    edits.sort_by(|a, b| a.span.start.cmp(&b.span.start).then(a.span.end.cmp(&b.span.end)));
    for w in edits.windows(2) {
        if w[0].span.end > w[1].span.start {
            return Err(GleanError::ValidationError(format!(
                "overlapping CST edits: {:?} and {:?}",
                w[0].span, w[1].span
            )));
        }
    }
    let mut out = String::with_capacity(source.len());
    let mut cursor = 0usize;
    for edit in edits {
        out.push_str(&source[cursor..edit.span.start]);
        out.push_str(&edit.replacement);
        cursor = edit.span.end;
    }
    out.push_str(&source[cursor..]);
    Ok(out)
}

/// Split off the first whitespace-delimited token, returning `(token, rest)`
/// where `rest` has leading ASCII whitespace skipped.
pub fn split_first_token(s: &str) -> (&str, &str) {
    let bytes = s.as_bytes();
    let mut idx = 0usize;
    while idx < bytes.len() && bytes[idx].is_ascii_whitespace() {
        idx += 1;
    }
    let start = idx;
    while idx < bytes.len() && !bytes[idx].is_ascii_whitespace() {
        idx += 1;
    }
    let token = &s[start..idx];
    while idx < bytes.len() && bytes[idx].is_ascii_whitespace() {
        idx += 1;
    }
    (token, &s[idx..])
}

/// True if `line` starts with a `YYYY-MM-DD` date token (optionally followed by
/// whitespace or end-of-line) at column 0.
pub fn is_header_line(line: &str) -> bool {
    if line.is_empty() || line.starts_with(' ') || line.starts_with('\t') || line.starts_with(';') {
        return false;
    }
    let (token, _) = split_first_token(line);
    token.len() == 10 && NaiveDate::parse_from_str(token, "%Y-%m-%d").is_ok()
}

/// Strip one leading `; ` or `;` prefix from a commented-out line.
pub fn strip_void_prefix(line: &str) -> &str {
    if let Some(rest) = line.strip_prefix("; ") {
        rest
    } else if let Some(rest) = line.strip_prefix(';') {
        rest
    } else {
        line
    }
}

/// True if `line` is a commented-out transaction header line (e.g. `; 2026-03-05 ! Payee`).
pub fn is_voided_header_line(line: &str) -> bool {
    line.starts_with(';') && is_header_line(strip_void_prefix(line))
}

/// Detected dominant line ending of `source` (`"\r\n"` if CRLF appears, else `"\n"`).
pub fn dominant_eol(source: &str) -> &'static str {
    if source.contains("\r\n") { "\r\n" } else { "\n" }
}

/// A parsed lossless journal document.
#[derive(Debug, Clone)]
pub struct JournalDocument {
    pub items: Vec<JournalItem>,
    pub eol: &'static str,
}

#[derive(Debug, Clone)]
pub enum JournalItem {
    Transaction(TxNode),
    VoidedTransaction(VoidedTxNode),
    AccountDirective {
        full_span: Range<usize>,
        line_num: u32,
    },
    Comment {
        full_span: Range<usize>,
        line_num: u32,
    },
    BlankLine {
        full_span: Range<usize>,
        line_num: u32,
    },
}

/// One live transaction block in the CST.
#[derive(Debug, Clone)]
pub struct TxNode {
    /// Byte span from the start of the header line through the end of the last
    /// body line (including its EOL).
    pub full_span: Range<usize>,
    /// Start byte offset including any attached column-0 comments directly above
    /// this transaction (used by `refile`).
    pub attached_leading_start: usize,
    /// Span of any immediately following blank separator line (empty range if none).
    pub trailing_blank_span: Range<usize>,
    /// Line indices (0-based into physical lines) of header and body end (exclusive).
    pub header_line_idx: usize,
    pub end_line_idx: usize,
    /// 1-based line number of the header.
    pub header_line: u32,
    /// Exact byte span of the header line text (excluding EOL) and full line (including EOL).
    pub header_text_span: Range<usize>,
    pub header_full_span: Range<usize>,
    pub date: NaiveDate,
    pub date_span: Range<usize>,
    pub flag: Option<char>,
    pub flag_span: Option<Range<usize>>,
    pub payee: String,
    pub payee_span: Range<usize>,
    pub tx_tags: Vec<String>,
    pub explicit_id: Option<Uuid>,
    pub id_line_span: Option<Range<usize>>,
    pub import_batch: Option<String>,
    /// Resolved transaction ID (explicit `; glean-id:` or stable content-derived v5 UUID).
    pub resolved_id: Uuid,
    /// Ordered body lines inside the transaction block.
    pub lines: Vec<TxLineNode>,
    /// Materialized domain `Transaction` (already validated and auto-balanced).
    pub transaction: Transaction,
}

#[derive(Debug, Clone)]
pub enum TxLineNode {
    GleanMeta {
        line_num: u32,
        full_span: Range<usize>,
        text_span: Range<usize>,
        key: String,
        value: String,
        /// Byte span of the value portion (trimmed) inside the source buffer.
        value_span: Range<usize>,
        /// Byte span of the leading value token (up to whitespace or `,`) inside source.
        leading_token_span: Range<usize>,
        meta: Option<GleanMeta>,
    },
    Comment {
        line_num: u32,
        full_span: Range<usize>,
        text_span: Range<usize>,
        column_zero: bool,
    },
    Posting(PostingNode),
}

#[derive(Debug, Clone)]
pub struct PostingNode {
    pub line_num: u32,
    pub full_span: Range<usize>,
    pub text_span: Range<usize>,
    pub indent_end: usize,
    pub account: String,
    pub account_span: Range<usize>,
    pub amount: Option<Decimal>,
    pub amount_span: Option<Range<usize>>,
    pub balance_assertion: Option<Decimal>,
    pub assertion_strict: bool,
    pub assertion_span: Option<Range<usize>>,
    /// Span from `;` to end of `text_span`, if a comment exists.
    pub comment_span: Option<Range<usize>>,
    pub tags: Vec<String>,
}

/// One commented-out (voided) transaction block in the CST.
#[derive(Debug, Clone)]
pub struct VoidedTxNode {
    /// Byte span from the start of the optional `; glean-void:` marker (or the
    /// voided header if no marker) through the end of the last voided body line.
    pub full_span: Range<usize>,
    /// Start byte offset including any attached leading comments above the marker.
    pub attached_leading_start: usize,
    /// Span of any immediately following blank separator line (empty range if none).
    pub trailing_blank_span: Range<usize>,
    /// Span of the `; glean-void: ...` marker line if directly above the header.
    pub marker_span: Option<Range<usize>>,
    pub marker_text: Option<String>,
    /// Span of the voided transaction lines themselves (excluding the marker).
    pub body_span: Range<usize>,
    pub header_line: u32,
    pub date: NaiveDate,
    pub payee: String,
    pub explicit_id: Option<Uuid>,
    pub import_batch: Option<String>,
    pub line_spans: Vec<Range<usize>>,
}

/// Key keys a transaction-level comment may carry for spreading.
fn is_spreading_tag(tag: &str) -> bool {
    let key = tag.split(':').next().unwrap_or("").trim().to_ascii_lowercase();
    matches!(key.as_str(), "life" | "resale" | "salvage" | "spread" | "spread-end")
}

fn spreading_tags(comment: &str) -> Vec<String> {
    if comment.trim_start().starts_with("glean-") {
        return Vec::new();
    }
    comment
        .split(',')
        .map(|t| t.trim().to_string())
        .filter(|t| !t.is_empty() && is_spreading_tag(t))
        .collect()
}

fn is_indented(line: &str) -> bool {
    line.starts_with(' ') || line.starts_with('\t')
}

/// Parse an entire journal buffer into the canonical CST.
///
/// When `strict_transactions` is `true`, every live transaction is fully parsed
/// and validated (dates, account separators, amounts, assertions, single elided
/// posting, and double-entry zero-sum balance). This is the mode used by both
/// `parse_journal_str` and `journal_rewriter`.
///
/// When `strict_transactions` is `false` (used by structural scanners like
/// `refile` or `find_voided` on files that may contain arbitrary hand-edited
/// comments or non-standard lines), block boundaries are parsed using the exact
/// same grammar while tolerating unparseable body lines.
pub fn parse_document(
    source: &str,
    source_file: &str,
    id_key: &str,
) -> Result<JournalDocument> {
    let raw_lines = split_raw_lines(source);
    let eol = dominant_eol(source);
    let mut items = Vec::new();
    let mut occurrence_counts: HashMap<String, u32> = HashMap::new();
    let mut i = 0usize;
    let mut claimed_until_line = 0usize;

    while i < raw_lines.len() {
        let rl = &raw_lines[i];
        let text = rl.text;

        if text.trim().is_empty() {
            items.push(JournalItem::BlankLine {
                full_span: rl.full_span.clone(),
                line_num: rl.line_num,
            });
            i += 1;
            continue;
        }

        // Account directive block: `account ...` + indented metadata lines.
        if text.starts_with("account ") {
            let start_byte = rl.full_span.start;
            let start_line_num = rl.line_num;
            let mut j = i + 1;
            while j < raw_lines.len()
                && is_indented(raw_lines[j].text)
                && !raw_lines[j].text.trim().is_empty()
            {
                j += 1;
            }
            let end_byte = raw_lines[j - 1].full_span.end;
            items.push(JournalItem::AccountDirective {
                full_span: start_byte..end_byte,
                line_num: start_line_num,
            });
            claimed_until_line = j;
            i = j;
            continue;
        }

        // Voided transaction block: optional `; glean-void:` marker directly
        // followed by a commented-out header, OR a bare commented-out header.
        if text.starts_with(VOID_MARKER)
            && i + 1 < raw_lines.len()
            && is_voided_header_line(raw_lines[i + 1].text)
        {
            let (node, next_i) = parse_voided_block(
                &raw_lines,
                Some(i),
                i + 1,
                claimed_until_line,
            );
            items.push(JournalItem::VoidedTransaction(node));
            claimed_until_line = next_i;
            i = next_i;
            continue;
        }

        if is_voided_header_line(text) {
            let (node, next_i) = parse_voided_block(
                &raw_lines,
                None,
                i,
                claimed_until_line,
            );
            items.push(JournalItem::VoidedTransaction(node));
            claimed_until_line = next_i;
            i = next_i;
            continue;
        }

        // Top-level column-0 comment line (not a voided header/marker).
        if text.starts_with(';') {
            items.push(JournalItem::Comment {
                full_span: rl.full_span.clone(),
                line_num: rl.line_num,
            });
            i += 1;
            continue;
        }

        // Indented orphan line outside any transaction or account directive -> ignore
        // (matches prior parser behavior).
        if is_indented(text) {
            items.push(JournalItem::Comment {
                full_span: rl.full_span.clone(),
                line_num: rl.line_num,
            });
            i += 1;
            continue;
        }

        // Live transaction header (column 0, non-comment, non-account).
        // Unified live block boundary rule:
        // Consume indented non-blank lines; also keep mid-block column-0 `;`
        // comments ONLY if followed by at least one more indented line before
        // any blank line, voided block, account directive, or next header.
        let mut last_body = i;
        let mut j = i + 1;
        while j < raw_lines.len() {
            let l = raw_lines[j].text;
            if l.trim().is_empty() {
                break;
            }
            if is_indented(l) {
                last_body = j;
                j += 1;
                continue;
            }
            if l.starts_with(';') && !l.starts_with(VOID_MARKER) && !is_voided_header_line(l) {
                // Tentatively step over column-0 comment; `last_body` only advances
                // if a subsequent indented line actually belongs to this transaction.
                j += 1;
                continue;
            }
            break;
        }
        let block_end_idx = last_body + 1;

        let node = parse_live_transaction(
            source,
            &raw_lines,
            i,
            block_end_idx,
            claimed_until_line,
            source_file,
            id_key,
            &mut occurrence_counts,
        )?;
        items.push(JournalItem::Transaction(node));
        claimed_until_line = block_end_idx;
        i = block_end_idx;
    }

    Ok(JournalDocument { items, eol })
}

/// Compute attached leading column-0 comment start byte offset for a block
/// starting at `anchor_idx` (header or void marker). Matches `refile`'s rule:
/// contiguous column-0 `;` comments immediately above (not past `claimed_until_line`),
/// except a run reaching line 0 (file preamble) stays behind.
fn attached_leading_start(
    raw_lines: &[RawLine<'_>],
    anchor_idx: usize,
    claimed_until_line: usize,
    is_voided_with_marker: bool,
) -> usize {
    let mut start = anchor_idx;
    while start > claimed_until_line
        && raw_lines[start - 1].text.starts_with(';')
        && !raw_lines[start - 1].text.trim().is_empty()
    {
        start -= 1;
    }
    if start == 0 && start < anchor_idx {
        // File preamble stays put; for a voided block whose marker is at anchor_idx,
        // anchor_idx already includes the marker.
        let _ = is_voided_with_marker;
        return raw_lines[anchor_idx].full_span.start;
    }
    raw_lines[start].full_span.start
}

fn trailing_blank_span(raw_lines: &[RawLine<'_>], end_idx: usize) -> Range<usize> {
    if end_idx < raw_lines.len() && raw_lines[end_idx].text.trim().is_empty() {
        raw_lines[end_idx].full_span.clone()
    } else {
        let pos = if end_idx > 0 {
            raw_lines[end_idx - 1].full_span.end
        } else {
            0
        };
        pos..pos
    }
}

fn parse_voided_block(
    raw_lines: &[RawLine<'_>],
    marker_idx: Option<usize>,
    header_idx: usize,
    claimed_until_line: usize,
) -> (VoidedTxNode, usize) {
    // Walk contiguous `;`-prefixed body lines (indented after stripping `; `),
    // also tolerating mid-block commented-out column-0 comments if more
    // commented-out indented lines follow.
    let mut last_body = header_idx;
    let mut j = header_idx + 1;
    while j < raw_lines.len() {
        let l = raw_lines[j].text;
        if !l.starts_with(';') {
            break;
        }
        let stripped = strip_void_prefix(l);
        if stripped.trim().is_empty() {
            break;
        }
        if is_indented(stripped) {
            last_body = j;
            j += 1;
            continue;
        }
        if stripped.starts_with(';') && !is_voided_header_line(l) && !l.starts_with(VOID_MARKER) {
            j += 1;
            continue;
        }
        break;
    }
    let end_idx = last_body + 1;
    let anchor_idx = marker_idx.unwrap_or(header_idx);
    let attached_start = attached_leading_start(
        raw_lines,
        anchor_idx,
        claimed_until_line,
        marker_idx.is_some(),
    );

    let stripped_header = strip_void_prefix(raw_lines[header_idx].text);
    let (date_tok, after_date) = split_first_token(stripped_header);
    let date = NaiveDate::parse_from_str(date_tok, "%Y-%m-%d").expect("verified by is_voided_header_line");
    let (second, after_second) = split_first_token(after_date);
    let rest = match second {
        "*" | "!" => after_second,
        _ => after_date,
    };
    let payee = match rest.find(';') {
        Some(idx) => rest[..idx].trim_end().to_string(),
        None => rest.trim_end().to_string(),
    };

    let mut explicit_id = None;
    let mut import_batch = None;
    let mut line_spans = Vec::with_capacity(end_idx - header_idx);
    for idx in header_idx..end_idx {
        line_spans.push(raw_lines[idx].full_span.clone());
        if idx > header_idx {
            let stripped = strip_void_prefix(raw_lines[idx].text);
            if let Some(meta) = parse_glean_comment(stripped) {
                match meta {
                    GleanMeta::Id(u) => explicit_id = Some(u),
                    GleanMeta::ImportBatch(b) => import_batch = Some(b),
                    _ => {}
                }
            }
        }
    }

    let full_start = raw_lines[anchor_idx].full_span.start;
    let full_end = raw_lines[end_idx - 1].full_span.end;
    let body_start = raw_lines[header_idx].full_span.start;

    let node = VoidedTxNode {
        full_span: full_start..full_end,
        attached_leading_start: attached_start,
        trailing_blank_span: trailing_blank_span(raw_lines, end_idx),
        marker_span: marker_idx.map(|m| raw_lines[m].full_span.clone()),
        marker_text: marker_idx.map(|m| raw_lines[m].text.to_string()),
        body_span: body_start..full_end,
        header_line: raw_lines[header_idx].line_num,
        date,
        payee,
        explicit_id,
        import_batch,
        line_spans,
    };
    (node, end_idx)
}

#[allow(clippy::too_many_arguments)]
fn parse_live_transaction(
    source: &str,
    raw_lines: &[RawLine<'_>],
    header_idx: usize,
    end_idx: usize,
    claimed_until_line: usize,
    source_file: &str,
    id_key: &str,
    occurrence_counts: &mut HashMap<String, u32>,
) -> Result<TxNode> {
    let header_rl = &raw_lines[header_idx];
    let header = header_rl.text;
    let h_base = header_rl.text_span.start;

    let (date_str, after_date) = split_first_token(header);
    let date = NaiveDate::parse_from_str(date_str, "%Y-%m-%d").map_err(|_| {
        GleanError::ParseError {
            file: source_file.to_string(),
            line: header_rl.line_num,
            message: format!("invalid date: {date_str}"),
        }
    })?;
    let date_start_rel = header.find(date_str).unwrap_or(0);
    let date_span = (h_base + date_start_rel)..(h_base + date_start_rel + date_str.len());

    let after_date_rel = header.len() - after_date.len();
    let (second, after_second) = split_first_token(after_date);
    let (reviewed, header_marked, flag, flag_span, rest) = match second {
        "*" => (
            true,
            true,
            Some('*'),
            Some((h_base + after_date_rel)..(h_base + after_date_rel + 1)),
            after_second,
        ),
        "!" => (
            false,
            true,
            Some('!'),
            Some((h_base + after_date_rel)..(h_base + after_date_rel + 1)),
            after_second,
        ),
        _ => (false, false, None, None, after_date),
    };
    let rest_rel = header.len() - rest.len();
    let (payee, payee_len, mut tx_tags) = match rest.find(';') {
        Some(i) => {
            let p = rest[..i].trim_end();
            (p.to_string(), p.len(), spreading_tags(&rest[i + 1..]))
        }
        None => {
            let p = rest.trim_end();
            (p.to_string(), p.len(), Vec::new())
        }
    };
    let payee_span = (h_base + rest_rel)..(h_base + rest_rel + payee_len);

    let mut explicit_id: Option<Uuid> = None;
    let mut id_line_span: Option<Range<usize>> = None;
    let mut reviewed_val = reviewed;
    let mut reviewed_by: Option<String> = None;
    let mut transfer_pair: Option<Uuid> = None;
    let mut reimburses: Option<Uuid> = None;
    let mut import_source: Option<String> = None;
    let mut import_file: Option<String> = None;
    let mut import_line: Option<u32> = None;
    let mut import_batch: Option<String> = None;
    let mut auto_categorized = false;
    let mut notes: Option<String> = None;

    let mut cst_lines = Vec::with_capacity(end_idx - header_idx - 1);
    let mut postings: Vec<Posting> = Vec::new();
    let mut elided: Option<(String, Vec<String>, Option<Decimal>)> = None;

    for idx in (header_idx + 1)..end_idx {
        let rl = &raw_lines[idx];
        let line = rl.text;
        let base = rl.text_span.start;

        if !is_indented(line) {
            // Mid-block column-0 `;` comment.
            cst_lines.push(TxLineNode::Comment {
                line_num: rl.line_num,
                full_span: rl.full_span.clone(),
                text_span: rl.text_span.clone(),
                column_zero: true,
            });
            continue;
        }

        let trimmed = line.trim_start();
        if let Some(comment) = trimmed.strip_prefix(';') {
            if let Some(rest_glean) = trimmed.strip_prefix("; glean-") {
                if let Some((key, raw_val)) = rest_glean.split_once(':') {
                    let meta = parse_glean_comment(line);
                    let val_trimmed = raw_val.trim();
                    let after_colon_rel = line.len() - raw_val.len();
                    let ws_after = raw_val.len() - raw_val.trim_start().len();
                    let val_start = base + after_colon_rel + ws_after;
                    let val_end = val_start + val_trimmed.len();
                    let lead_rest = &source[val_start..rl.text_span.end];
                    let lead_len = lead_rest
                        .find(|c: char| c.is_ascii_whitespace() || c == ',')
                        .unwrap_or(lead_rest.len());

                    if let Some(ref m) = meta {
                        match m {
                            GleanMeta::Id(v) => {
                                explicit_id = Some(*v);
                                id_line_span = Some(rl.full_span.clone());
                            }
                            GleanMeta::Reviewed(v) => {
                                if !header_marked {
                                    reviewed_val = *v;
                                }
                            }
                            GleanMeta::ReviewedBy(v) => reviewed_by = Some(v.clone()),
                            GleanMeta::TransferPair(v) => transfer_pair = Some(*v),
                            GleanMeta::Reimburses(v) => reimburses = Some(*v),
                            GleanMeta::ImportSource(v) => import_source = Some(v.clone()),
                            GleanMeta::ImportFile(v) => import_file = Some(v.clone()),
                            GleanMeta::ImportLine(v) => import_line = Some(*v),
                            GleanMeta::ImportBatch(v) => import_batch = Some(v.clone()),
                            GleanMeta::AutoCategorized(v) => auto_categorized = *v,
                            GleanMeta::Notes(v) => notes = Some(v.clone()),
                            _ => {}
                        }
                    }

                    cst_lines.push(TxLineNode::GleanMeta {
                        line_num: rl.line_num,
                        full_span: rl.full_span.clone(),
                        text_span: rl.text_span.clone(),
                        key: key.to_string(),
                        value: val_trimmed.to_string(),
                        value_span: val_start..val_end,
                        leading_token_span: val_start..(val_start + lead_len),
                        meta,
                    });
                    continue;
                }
            }

            // Regular indented comment (not `; glean-key: value`).
            if postings.is_empty() && elided.is_none() {
                tx_tags.extend(spreading_tags(comment));
            }
            cst_lines.push(TxLineNode::Comment {
                line_num: rl.line_num,
                full_span: rl.full_span.clone(),
                text_span: rl.text_span.clone(),
                column_zero: false,
            });
            continue;
        }

        // Indented posting line.
        let pnode = parse_posting_line(rl, source_file)?;
        if let Some(amt) = pnode.amount {
            postings.push(Posting {
                account: pnode.account.clone(),
                amount: amt,
                currency: "USD".to_string(),
                tags: pnode.tags.clone(),
                balance_assertion: pnode.balance_assertion,
            });
        } else {
            if elided.is_some() {
                return Err(GleanError::ParseError {
                    file: source_file.to_string(),
                    line: rl.line_num,
                    message: "transaction has more than one posting with no amount".to_string(),
                });
            }
            elided = Some((
                pnode.account.clone(),
                pnode.tags.clone(),
                pnode.balance_assertion,
            ));
        }
        cst_lines.push(TxLineNode::Posting(pnode));
    }

    // Balance invariant:
    // - If one posting was elided, fill it with `-sum(explicit)`.
    // - If all postings have explicit amounts, enforce exact double-entry zero-sum!
    if let Some((account, tags, balance_assertion)) = elided.take() {
        let balance: Decimal = postings.iter().map(|p| p.amount).sum();
        postings.push(Posting {
            account,
            amount: -balance,
            currency: "USD".to_string(),
            tags,
            balance_assertion,
        });
    } else if !postings.is_empty() {
        let sum: Decimal = postings.iter().map(|p| p.amount).sum();
        if !sum.is_zero() {
            return Err(GleanError::ParseError {
                file: source_file.to_string(),
                line: header_rl.line_num,
                message: format!(
                    "transaction does not balance: postings sum to {sum} (expected 0)"
                ),
            });
        }
    }

    // Stable content-anchored ID for hand-written transactions without `; glean-id:`.
    // Survives inserting lines above the transaction AND moving the data dir.
    let resolved_id = explicit_id.unwrap_or_else(|| {
        let mut sig = format!("{id_key}|{}|{}", date.format("%Y-%m-%d"), payee);
        for p in &postings {
            sig.push('|');
            sig.push_str(&p.account);
            sig.push('=');
            sig.push_str(&p.amount.normalize().to_string());
        }
        let occ = occurrence_counts.entry(sig.clone()).or_insert(0);
        let idx = *occ;
        *occ += 1;
        Uuid::new_v5(&Uuid::NAMESPACE_OID, format!("{sig}#{idx}").as_bytes())
    });

    let transaction = Transaction {
        id: resolved_id,
        date,
        payee: payee.clone(),
        description: None,
        reviewed: reviewed_val,
        reviewed_by,
        transfer_pair,
        reimburses,
        import_source,
        import_file,
        import_line,
        import_batch: import_batch.clone(),
        auto_categorized,
        notes,
        journal_file: source_file.to_string(),
        journal_line: header_rl.line_num,
        postings,
    };

    let attached_start = attached_leading_start(raw_lines, header_idx, claimed_until_line, false);
    let full_span = raw_lines[header_idx].full_span.start..raw_lines[end_idx - 1].full_span.end;

    Ok(TxNode {
        full_span,
        attached_leading_start: attached_start,
        trailing_blank_span: trailing_blank_span(raw_lines, end_idx),
        header_line_idx: header_idx,
        end_line_idx: end_idx,
        header_line: header_rl.line_num,
        header_text_span: header_rl.text_span.clone(),
        header_full_span: header_rl.full_span.clone(),
        date,
        date_span,
        flag,
        flag_span,
        payee,
        payee_span,
        tx_tags,
        explicit_id,
        id_line_span,
        import_batch,
        resolved_id,
        lines: cst_lines,
        transaction,
    })
}

fn parse_posting_line(rl: &RawLine<'_>, source_file: &str) -> Result<PostingNode> {
    let line = rl.text;
    let base = rl.text_span.start;
    let line_num = rl.line_num;

    check_account_separator(line, line_num, source_file)?;

    let tags = parse_posting_tags(line);
    let (clean, comment_span) = match line.find(';') {
        Some(i) => (&line[..i], Some((base + i)..rl.text_span.end)),
        None => (line, None),
    };

    let indent_len = line.len() - line.trim_start().len();
    let indent_end = base + indent_len;
    let body = &clean[indent_len..];
    let (acct_tok, after_acct) = split_first_token(body);
    let account = acct_tok.to_string();
    let account_span = indent_end..(indent_end + acct_tok.len());

    let after_trim = after_acct.trim();
    if after_trim.is_empty() {
        return Ok(PostingNode {
            line_num,
            full_span: rl.full_span.clone(),
            text_span: rl.text_span.clone(),
            indent_end,
            account,
            account_span,
            amount: None,
            amount_span: None,
            balance_assertion: None,
            assertion_strict: false,
            assertion_span: None,
            comment_span,
            tags,
        });
    }

    let after_acct_offset = base + indent_len + (body.len() - after_acct.len());

    // Assertion-only posting: `assets:checking    = $100.00` (elided amount).
    if after_trim.starts_with('=') {
        let (assertion, strict) = parse_assertion(after_trim, line_num, source_file)?;
        return Ok(PostingNode {
            line_num,
            full_span: rl.full_span.clone(),
            text_span: rl.text_span.clone(),
            indent_end,
            account,
            account_span,
            amount: None,
            amount_span: None,
            balance_assertion: Some(assertion),
            assertion_strict: strict,
            assertion_span: Some(after_acct_offset..(after_acct_offset + after_trim.len())),
            comment_span,
            tags,
        });
    }

    // Parse amount token (supporting spaced commodity `$ 50.00`, `-$ 50.00`, `$ -50.00`)
    // and optional trailing balance assertion (`= ...` or `== ...`).
    let parts: Vec<&str> = clean.split_whitespace().collect();
    let joined;
    let (amount_token, amount_token_count) = if matches!(parts[1], "$" | "-$" | "+$")
        && parts.get(2).is_some_and(|t| {
            t.starts_with(|c: char| c.is_ascii_digit() || c == '-' || c == '+' || c == '.')
        })
    {
        joined = format!("{}{}", parts[1], parts[2]);
        (joined.as_str(), 2usize)
    } else {
        (parts[1], 1usize)
    };

    let (amount_str, assertion_raw) = match amount_token.find('=') {
        Some(eq_pos) => {
            // Assertion began tightly attached inside the amount token (e.g. `-$50.00=$-50.00`).
            let raw_eq_pos = after_trim.find('=').unwrap();
            (&amount_token[..eq_pos], Some(&after_trim[raw_eq_pos..]))
        }
        None => {
            if let Some(next) = parts.get(1 + amount_token_count) {
                if !next.starts_with('=') {
                    return Err(GleanError::ParseError {
                        file: source_file.to_string(),
                        line: line_num,
                        message: format!("unsupported posting syntax after amount: {next}"),
                    });
                }
                let raw_eq_pos = after_trim.find('=').unwrap();
                (amount_token, Some(&after_trim[raw_eq_pos..]))
            } else {
                (amount_token, None)
            }
        }
    };

    let amount = parse_amount(amount_str, line_num, source_file)?;
    let amount_end_rel = match after_trim.find('=') {
        Some(eq) => after_trim[..eq].trim_end().len(),
        None => after_trim.len(),
    };
    let amount_span = Some(after_acct_offset..(after_acct_offset + amount_end_rel));

    let (balance_assertion, assertion_strict, assertion_span) = match assertion_raw {
        Some(raw) => {
            let (val, strict) = parse_assertion(raw, line_num, source_file)?;
            let eq_rel = after_trim.find('=').unwrap();
            let start = after_acct_offset + eq_rel;
            let end = after_acct_offset + after_trim.len();
            (Some(val), strict, Some(start..end))
        }
        None => (None, false, None),
    };

    Ok(PostingNode {
        line_num,
        full_span: rl.full_span.clone(),
        text_span: rl.text_span.clone(),
        indent_end,
        account,
        account_span,
        amount: Some(amount),
        amount_span,
        balance_assertion,
        assertion_strict,
        assertion_span,
        comment_span,
        tags,
    })
}

fn parse_assertion(raw: &str, line_num: u32, source_file: &str) -> Result<(Decimal, bool)> {
    let trimmed = raw.trim();
    let (strict, rest) = if let Some(r) = trimmed.strip_prefix("==") {
        (true, r.trim())
    } else if let Some(r) = trimmed.strip_prefix('=') {
        (false, r.trim())
    } else {
        return Err(GleanError::ParseError {
            file: source_file.to_string(),
            line: line_num,
            message: format!("invalid balance assertion: {raw}"),
        });
    };
    // Allow optional `*` subaccount assertion prefix (`=*` / `==*`) or spaced `$ 100.00`.
    let rest = rest.strip_prefix('*').map(str::trim).unwrap_or(rest);
    let compact: String = rest.chars().filter(|c| !c.is_ascii_whitespace()).collect();
    let val = parse_amount(&compact, line_num, source_file)?;
    Ok((val, strict))
}

fn check_account_separator(line: &str, line_num: u32, source_file: &str) -> Result<()> {
    let body = line.trim_start();
    let mut end = body.len();
    let mut chars = body.char_indices().peekable();
    while let Some((i, c)) = chars.next() {
        if c.is_whitespace() && chars.peek().is_none_or(|&(_, n)| n.is_whitespace()) {
            end = i;
            break;
        }
    }
    let span = &body[..end];
    let Some(k) = span.find(|c: char| c.is_whitespace() || c == ';') else {
        return Ok(());
    };
    let (account, after) = (&span[..k], body[k..].trim_start());
    let what = match after.chars().next() {
        Some(';') => Some("the comment"),
        Some('=') => Some("the balance assertion"),
        Some(c) if c.is_ascii_digit() || matches!(c, '$' | '-' | '+' | '.') => Some("the amount"),
        _ => None,
    };
    let message = match what {
        None if matches!(account, "*" | "!") => format!(
            "posting status marks (\"{account}\" before the account) are not supported by glean: \
             remove the \"{account}\" from \"{}\"",
            body.trim_end()
        ),
        Some(what) => format!(
            "the account is not followed by two or more spaces, so hledger reads \"{span}\" \
             as one account name{}. Put two or more spaces between the account and {what}: \"{account}  {after}\"",
            if what == "the amount" { ", with no amount" } else { "" },
        ),
        None => format!(
            "account name \"{span}\" contains a space: hledger reads it as one account, \
             but glean does not support spaces in account names: rename the account without spaces"
        ),
    };
    Err(GleanError::ParseError {
        file: source_file.to_string(),
        line: line_num,
        message,
    })
}

pub(crate) fn parse_amount(s: &str, line: u32, source_file: &str) -> Result<Decimal> {
    let clean = s.replace(['$', ','], "");
    Decimal::from_str(&clean).map_err(|_| GleanError::ParseError {
        file: source_file.to_string(),
        line,
        message: format!("invalid amount: {s}"),
    })
}

impl JournalDocument {
    /// Find a live transaction by explicit `; glean-id:` or resolved content-derived ID.
    pub fn find_tx(&self, tx_id: Uuid) -> Option<&TxNode> {
        self.items.iter().find_map(|item| match item {
            JournalItem::Transaction(tx) if tx.resolved_id == tx_id => Some(tx),
            _ => None,
        })
    }

    /// Iterate all live transaction CST nodes in document order.
    pub fn transactions(&self) -> impl Iterator<Item = &TxNode> {
        self.items.iter().filter_map(|item| match item {
            JournalItem::Transaction(tx) => Some(tx),
            _ => None,
        })
    }

    /// Iterate all voided transaction CST nodes in document order.
    pub fn voided_transactions(&self) -> impl Iterator<Item = &VoidedTxNode> {
        self.items.iter().filter_map(|item| match item {
            JournalItem::VoidedTransaction(v) => Some(v),
            _ => None,
        })
    }
}
