use crate::error::{GleanError, Result};
use crate::importer::writer::format_amount;
use crate::models::split::SplitAllocation;
use crate::parser::journal::split_first_token;
use chrono::NaiveDate;
use rust_decimal::Decimal;
use std::str::FromStr;
use uuid::Uuid;

/// Find the line index whose trimmed contents exactly equal `; glean-id: <tx_id>`.
///
/// Exact match (not substring) so a UUID embedded in a free comment or payee
/// can't anchor the rewriter to the wrong line.
fn find_id_line(lines: &[&str], tx_id: Uuid) -> Result<usize> {
    let needle = format!("; glean-id: {}", tx_id);
    lines
        .iter()
        .enumerate()
        .find(|(_, l)| l.trim() == needle.as_str())
        .map(|(i, _)| i)
        .ok_or_else(|| GleanError::NotFound(format!("Transaction {} not found in journal", tx_id)))
}

/// Walk backward from `id_idx` to find the transaction header line.
///
/// The header is the first non-indented, non-empty, non-comment line at or
/// above `id_idx`. This is robust against free comments or extra metadata
/// between the header and the `; glean-id:` line.
fn find_header_line(lines: &[&str], id_idx: usize) -> Option<usize> {
    for i in (0..=id_idx).rev() {
        let line = lines[i];
        let trimmed = line.trim_start();
        if trimmed.is_empty() { continue; }
        let is_indented = line.starts_with(' ') || line.starts_with('\t');
        if !is_indented && !trimmed.starts_with(';') {
            return Some(i);
        }
    }
    None
}

/// Find the index of the first blank line at or after `start_idx`.
/// Returns `lines.len()` if none found (EOF terminates the block).
fn block_end(lines: &[&str], start_idx: usize) -> usize {
    lines[start_idx..]
        .iter()
        .position(|l| l.trim().is_empty())
        .map(|offset| start_idx + offset)
        .unwrap_or(lines.len())
}

/// Reassemble lines into a String, preserving the original trailing newline.
fn reassemble(lines: Vec<String>, original_ended_with_newline: bool) -> String {
    let mut out = lines.join("\n");
    if original_ended_with_newline {
        out.push('\n');
    }
    out
}

/// Insert or replace a `; key: value` comment in the target transaction block.
///
/// - If the key already exists in the block, replace it in place.
/// - Otherwise, insert a new line immediately after the `; glean-id:` line.
pub fn set_transaction_comment(
    journal_text: &str,
    tx_id: Uuid,
    key: &str,
    value: &str,
) -> Result<String> {
    let lines: Vec<&str> = journal_text.lines().collect();
    let id_idx = find_id_line(&lines, tx_id)?;
    let end = block_end(&lines, id_idx);
    let new_comment = format!("    ; {}: {}", key, value);
    let prefix = format!("; {}:", key);

    // Look for an existing occurrence of this key inside the transaction block
    let existing_offset = lines[id_idx..end]
        .iter()
        .position(|l| l.trim_start().starts_with(&prefix));

    let mut result: Vec<String> = lines.iter().map(|l| l.to_string()).collect();
    if let Some(offset) = existing_offset {
        result[id_idx + offset] = new_comment;
    } else {
        result.insert(id_idx + 1, new_comment);
    }

    Ok(reassemble(result, journal_text.ends_with('\n')))
}

/// Byte offset of the status-flag token in a transaction header, with the token.
///
/// hledger's header grammar is `DATE [STATUS] [(CODE)] [PAYEE]`, so the status
/// mark is the whitespace-delimited token immediately after the date — never a
/// ` ! ` that happens to sit inside a payee. Returns `None` when that token is
/// absent or is not a flag (an unmarked transaction).
///
/// Tokenised with the parser's own `split_first_token`, so the rewriter cannot
/// decide the flag sits somewhere the parser does not (report `A:A-JR-2` is
/// that bug class). `split_first_token` consumes the whitespace after the token
/// it returns, so `after_date` — a suffix slice of `header` — begins exactly at
/// the second token, and its offset is the difference in lengths.
fn header_flag_span(header: &str) -> Option<(usize, &str)> {
    let (_date, after_date) = split_first_token(header);
    let start = header.len() - after_date.len();
    let (token, _) = split_first_token(after_date);
    if token == "!" || token == "*" { Some((start, token)) } else { None }
}

/// One `; glean-reviewed:` line inside a transaction block.
struct ReviewedComment {
    /// Index into `lines`.
    line: usize,
    /// Byte range of the leading boolean token *within that line*, so a repair
    /// splices over exactly that and nothing else. The rest of the line is
    /// user data: the indentation, the spacing after the `:`, any trailing
    /// whitespace, and — because hledger reads a comment as a comma-separated
    /// tag list — any further tags. Rebuilding the line from a template
    /// instead silently ate `kid:emma` out of
    /// `; glean-reviewed: false, kid:emma`.
    token: std::ops::Range<usize>,
    /// What the line currently says, read exactly as `parse_glean_comment`
    /// reads it: the *whole* remainder after the `:`, trimmed, compared
    /// against `"true"`. Not the leading token — the parser does not split the
    /// tag list either, and the rewriter must not decide the file says
    /// something the parser would not agree it says.
    states: bool,
}

/// Every `; glean-reviewed:` line in a transaction block.
///
/// The line must be **indented**, and carry the exact `"; glean-"` prefix
/// after a `trim_start`, with the key ending at the `:` — which is precisely
/// the set of lines `parse_journal_str` feeds to `parse_glean_comment`
/// (`parser/journal.rs`: a top-level `;` line is skipped before the indented
/// branch is reached). So a `;glean-reviewed:` the parser ignores stays
/// ignored, a column-0 one it never reads is never rewritten, and the colon
/// keeps `; glean-reviewed-by: dad` out of it.
///
/// The search starts *below the header* rather than below `; glean-id:`,
/// because nothing requires the tag to sit after the id line. All matches are
/// returned, not the first: a block that repeats the tag would otherwise keep
/// contradicting itself after a repair that only reached one of them.
fn reviewed_comments(lines: &[&str], header_idx: usize, end: usize) -> Vec<ReviewedComment> {
    ((header_idx + 1)..end)
        .filter_map(|idx| {
            let line = lines[idx];
            // The parser's own indentation test (`parser/journal.rs`, and
            // `is_posting_line` below): any leading space or tab.
            if !(line.starts_with(' ') || line.starts_with('\t')) {
                return None;
            }
            let trimmed = line.trim_start();
            let after_colon = trimmed.strip_prefix("; glean-reviewed:")?;

            // Where the value begins inside `line`: `after_colon` is a suffix
            // slice of `line`, so its offset is the difference in lengths.
            let value_start = line.len() - after_colon.len();
            let value_start = value_start + (after_colon.len() - after_colon.trim_start().len());
            // The boolean ends at the first whitespace or comma — a comma
            // because that is where hledger's next tag begins. ASCII bytes
            // never appear inside a UTF-8 multi-byte sequence, so both offsets
            // are char boundaries.
            let rest = &line[value_start..];
            let token_len = rest
                .find(|c: char| c.is_ascii_whitespace() || c == ',')
                .unwrap_or(rest.len());

            Some(ReviewedComment {
                line: idx,
                token: value_start..(value_start + token_len),
                states: after_colon.trim() == "true",
            })
        })
        .collect()
}

/// Change the transaction flag (`!` ↔ `*`) in the header line.
///
/// The header is the first non-indented, non-comment line at or above
/// `; glean-id:`. Format: `YYYY-MM-DD ! Payee` or `YYYY-MM-DD * Payee`.
///
/// Only the status token immediately after the date is considered. Matching
/// the first ` ! ` anywhere in the line instead used to rewrite the payee of a
/// flagless header (`2026-01-05 Hey ! You Cafe`) and report success — payee
/// text is user/statement data glean must never silently edit (VISION #3).
///
/// A `; glean-reviewed:` comment in the same block is kept in step with the
/// flag — never added, only corrected, and corrected by splicing the boolean
/// token alone. See the body and `reviewed_comments`.
///
/// Any call that does write goes through `reassemble`, which joins with `\n`
/// after `lines()` has dropped every `\r`, so a CRLF journal comes back LF.
/// That is what every real flag flip has always done; only the no-op path
/// avoids it, by returning the input verbatim.
///
/// Idempotent: setting the flag to the state the block already states, comment
/// included, is a byte-for-byte no-op success (e.g. re-reviewing, or splitting
/// an already-reviewed transaction). Only a header carrying neither flag is
/// rejected as malformed; `journal_path` and a 1-based line number make that
/// error point at the offending line.
pub fn set_transaction_flag(
    journal_text: &str,
    tx_id: Uuid,
    reviewed: bool,
    journal_path: &str,
) -> Result<String> {
    let lines: Vec<&str> = journal_text.lines().collect();
    let id_idx = find_id_line(&lines, tx_id)?;
    let header_idx = find_header_line(&lines, id_idx).ok_or_else(|| GleanError::ParseError {
        file: journal_path.to_string(),
        line: (id_idx + 1) as u32,
        message: format!("No header line above glean-id for {}", tx_id),
    })?;
    let header = lines[header_idx];
    let new_flag = if reviewed { "*" } else { "!" };

    let (flag_start, flag) = match header_flag_span(header) {
        Some(found) => found,
        // Neither flag: an unmarked transaction. hledger accepts it, but glean's
        // review state has nowhere to live, so refuse rather than invent a spot.
        None => {
            return Err(GleanError::ParseError {
                file: journal_path.to_string(),
                line: (header_idx + 1) as u32,
                message: format!(
                    "Transaction {} header has neither '!' nor '*' flag: {}",
                    tx_id, header
                ),
            })
        }
    };
    // A journal may state the review status twice: this header flag and
    // glean's own `; glean-reviewed:` comment. The parser settles a
    // disagreement in the header's favour (`parser::journal::apply_meta`,
    // report `t·F4`), but leaving the comment contradicting the line it sits
    // under lies to the human reading the file and to any hledger tooling
    // keyed on the tag — which is how `mark_reviewed` came to write `*` beside
    // `; glean-reviewed: false` and the next load read the transaction back as
    // pending. Both legs move together.
    //
    // Only ever *updated*, never introduced: glean's own writers don't emit
    // the tag, so a journal that never carried one doesn't acquire one here.
    let end = block_end(&lines, id_idx);
    let new_bool = if reviewed { "true" } else { "false" };
    let stale_comments: Vec<ReviewedComment> = reviewed_comments(&lines, header_idx, end)
        .into_iter()
        // Two conditions, and both are load-bearing. `states != reviewed`: the
        // line currently *means* the wrong thing, as the parser reads meaning.
        // The token check: splicing would actually change bytes. Without the
        // second, `; glean-reviewed: true, kid:emma` — which the parser reads
        // as false, since it compares the whole tag list against "true" —
        // would be "repaired" by writing `true` over `true`, rewriting the
        // journal for no change at all. Without the first, a value the parser
        // already agrees with but spells oddly (`yes` for false) would be
        // normalised, which is a byte change nobody licensed.
        .filter(|c| c.states != reviewed && &lines[c.line][c.token.clone()] != new_bool)
        .collect();

    if flag == new_flag && stale_comments.is_empty() {
        // Nothing to say that the file doesn't already say — a harmless no-op
        // so callers (e.g. splitting an already-reviewed transaction) succeed.
        // Returning the input verbatim also keeps it a *byte* no-op: `lines()`
        // drops `\r`, so reassembling a CRLF journal would silently rewrite
        // every line ending in it.
        return Ok(journal_text.to_string());
    }

    let mut result: Vec<String> = lines.iter().map(|l| l.to_string()).collect();
    if flag != new_flag {
        // Splice over the span `header_flag_span` actually matched. Measuring
        // it with the other branch's flag instead happened to work only
        // because both marks are one byte.
        result[header_idx] = format!(
            "{}{}{}",
            &header[..flag_start],
            new_flag,
            &header[flag_start + flag.len()..]
        );
    }
    for c in stale_comments {
        // Splice over the boolean token only — see `ReviewedComment::token`.
        let line = lines[c.line];
        result[c.line] = format!(
            "{}{}{}",
            &line[..c.token.start],
            new_bool,
            &line[c.token.end..]
        );
    }
    Ok(reassemble(result, journal_text.ends_with('\n')))
}

/// Append `tags` to every posting line of the transaction identified by `tx_id`.
///
/// Tag format: inline hledger-style comma-separated comment after the amount:
/// `    expenses:food  $10  ; kid:robin, trip:sample-2026`
///
/// - Postings with no existing comment get a new `  ; tag1, tag2` suffix.
/// - Postings with an existing inline comment have the new tags merged into
///   the existing comma-separated list (idempotent on duplicates).
/// - Passing an empty tag slice is a no-op (returns the input unchanged).
/// - All postings of the target transaction receive the tags (not just the
///   first one) so tag-based filtering works regardless of which leg the
///   user keys on.
pub fn append_posting_tags(
    journal_text: &str,
    tx_id: Uuid,
    tags: &[String],
) -> Result<String> {
    if tags.is_empty() {
        return Ok(journal_text.to_string());
    }

    let lines: Vec<&str> = journal_text.lines().collect();
    let id_idx = find_id_line(&lines, tx_id)?;
    let end = block_end(&lines, id_idx);

    let mut result: Vec<String> = lines.iter().map(|l| l.to_string()).collect();
    for idx in id_idx..end {
        let line = &lines[idx];
        if !is_posting_line(line) { continue; }
        result[idx] = append_tags_to_posting_line(line, tags);
    }

    Ok(reassemble(result, journal_text.ends_with('\n')))
}

/// True when the line looks like a posting (indented, not starting with `;`).
///
/// The indentation test is the parser's (`parser/journal.rs`): *any* leading
/// space or tab. hledger needs only one space, and a journal the user indented
/// with two — which glean parses and lists happily — must be editable too.
fn is_posting_line(line: &str) -> bool {
    (line.starts_with(' ') || line.starts_with('\t'))
        && !line.trim_start().starts_with(';')
        && !line.trim().is_empty()
}

/// Append tags to a single posting line, merging with any existing inline
/// comment. Deduplicates so idempotent calls don't bloat the list.
fn append_tags_to_posting_line(line: &str, new_tags: &[String]) -> String {
    // Split into (code, existing_comment_or_empty) at the first `;`.
    let (code_part, existing_tags_str) = match line.find(';') {
        Some(i) => (line[..i].trim_end().to_string(), line[i + 1..].to_string()),
        None    => (line.to_string(), String::new()),
    };

    let mut tag_list: Vec<String> = existing_tags_str
        .split(',')
        .map(|t| t.trim().to_string())
        .filter(|t| !t.is_empty())
        .collect();

    for tag in new_tags {
        let t = tag.trim().to_string();
        if t.is_empty() { continue; }
        if !tag_list.iter().any(|existing| existing == &t) {
            tag_list.push(t);
        }
    }

    if tag_list.is_empty() {
        return code_part;
    }
    format!("{}  ; {}", code_part, tag_list.join(", "))
}

/// Remove inline tags from every posting of the given transaction — the
/// inverse of [`append_posting_tags`].
///
/// Only a posting line whose tag list actually contains one of `tags` is
/// rewritten; every other line comes back byte-for-byte. When the last tag
/// leaves a line, the `  ; …` comment goes with it and the line is exactly
/// its code part again — so `append` then `remove` (or the reverse) on a line
/// that `append` itself formatted round-trips to the original text. A
/// `; glean-…` metadata comment is never treated as a tag list.
///
/// Removing a tag the transaction does not carry is a no-op, not an error;
/// an id that is not in the text is an error (as for every rewriter here).
pub fn remove_posting_tags(
    journal_text: &str,
    tx_id: Uuid,
    tags: &[String],
) -> Result<String> {
    let lines: Vec<&str> = journal_text.lines().collect();
    let id_idx = find_id_line(&lines, tx_id)?;
    if tags.is_empty() {
        return Ok(journal_text.to_string());
    }
    let end = block_end(&lines, id_idx);
    let doomed: Vec<&str> = tags.iter().map(|t| t.trim()).filter(|t| !t.is_empty()).collect();

    let mut result: Vec<String> = lines.iter().map(|l| l.to_string()).collect();
    let mut changed = false;
    for idx in id_idx..end {
        let line = lines[idx];
        if !is_posting_line(line) { continue; }
        if let Some(new_line) = remove_tags_from_posting_line(line, &doomed) {
            result[idx] = new_line;
            changed = true;
        }
    }
    if !changed {
        return Ok(journal_text.to_string());
    }
    Ok(reassemble(result, journal_text.ends_with('\n')))
}

/// `Some(rewritten line)` when the line's tag list held one of `doomed`,
/// `None` when the line is to be left exactly as it is.
fn remove_tags_from_posting_line(line: &str, doomed: &[&str]) -> Option<String> {
    let i = line.find(';')?;
    let comment = &line[i + 1..];
    if comment.trim().starts_with("glean-") {
        return None;
    }
    let existing: Vec<&str> = comment.split(',').map(str::trim).filter(|t| !t.is_empty()).collect();
    if !existing.iter().any(|t| doomed.contains(t)) {
        return None;
    }
    let kept: Vec<&str> = existing.into_iter().filter(|t| !doomed.contains(t)).collect();
    let code_part = line[..i].trim_end();
    if kept.is_empty() {
        Some(code_part.to_string())
    } else {
        Some(format!("{}  ; {}", code_part, kept.join(", ")))
    }
}

/// Replace `old_account` with `new_account` in a posting within the target block.
///
/// Posting line format: `    {account:<43}  {amount}[  ; inline-tags]` — at least
/// two spaces before the amount even for a long account, which hledger requires.
/// The replacement reformats the line using the same column alignment and
/// preserves any inline comment (`; tag, tag`) byte-for-byte.
pub fn replace_posting_account(
    journal_text: &str,
    tx_id: Uuid,
    old_account: &str,
    new_account: &str,
) -> Result<String> {
    let lines: Vec<&str> = journal_text.lines().collect();
    let id_idx = find_id_line(&lines, tx_id)?;
    let end = block_end(&lines, id_idx);

    // Find the posting line: indented (not a comment), account matches. The
    // indentation test is `is_posting_line`, i.e. the parser's own rule — any
    // leading space or tab. Requiring exactly four spaces here made a posting
    // glean had parsed and listed invisible to the rewriter.
    let posting_offset = lines[id_idx..end]
        .iter()
        .position(|l| is_posting_line(l) && l.split_whitespace().next() == Some(old_account));

    let posting_idx = id_idx
        + posting_offset.ok_or_else(|| {
            GleanError::NotFound(format!(
                "Account '{}' not found in transaction {}",
                old_account, tx_id
            ))
        })?;

    // Split at the inline-comment boundary so rsplit doesn't grab a tag token.
    let line = lines[posting_idx];
    let (code_part, comment_suffix) = match line.find(';') {
        Some(i) => (line[..i].trim_end(), &line[i..]),
        None    => (line.trim_end(), ""),
    };
    // Take the account token off the front and treat the rest as the amount.
    // Reading "the text after the last space" instead made the extraction
    // depend on the layout: it saw nothing at all in a tab-separated posting,
    // and on an amount-less one it yielded the ACCOUNT, which the re-render
    // then emitted as the amount — a line neither glean nor hledger can parse.
    // VISION #4 blesses the elided form, so an elided posting stays elided.
    let mut tokens = code_part.split_whitespace();
    tokens.next(); // the account being replaced
    let amount_str = tokens.collect::<Vec<&str>>().join(" ");
    let elided = amount_str.is_empty();

    let new_line = match (elided, comment_suffix.is_empty()) {
        (true, true) => format!("    {}", new_account),
        (true, false) => format!("    {}  {}", new_account, comment_suffix),
        (false, true) => format!("    {:<43}  {}", new_account, amount_str),
        (false, false) => format!("    {:<43}  {}  {}", new_account, amount_str, comment_suffix),
    };
    let mut result: Vec<String> = lines.iter().map(|l| l.to_string()).collect();
    result[posting_idx] = new_line;
    Ok(reassemble(result, journal_text.ends_with('\n')))
}

/// Replace the single category leg (`expenses:*` or `income:*`) of `tx_id` with
/// N split postings, preserving every other posting and every transaction-level
/// comment byte-for-byte.
///
/// The category leg is whatever the transaction is currently categorized as —
/// `expenses:uncategorized` on a fresh import, or a concrete account like
/// `expenses:food:groceries` on one that's already been categorized and
/// reviewed. Splitting is therefore allowed AFTER review: review is a signal,
/// not a one-way door.
///
/// Sign convention: the category leg's existing sign is copied onto every split
/// (positive for expense legs, negative for income legs). Callers pass positive
/// `SplitAllocation.amount` values; this helper applies the sign.
///
/// Returns:
/// - `(new_text, offset_amount)` — offset_amount is the original (signed)
///   amount of the posting that was removed, so the caller can verify the
///   sum of the splits balances.
///
/// Errors:
/// - `NotFound` if the transaction block has no `expenses:*`/`income:*` leg to
///   split (e.g., a pure transfer between asset/liability accounts).
/// - `ValidationError` if the block has more than one category leg (already a
///   split). Silently splitting one of them would be ambiguous, so we require
///   exactly one match.
pub fn replace_offset_with_splits(
    journal_text: &str,
    tx_id: Uuid,
    splits: &[SplitAllocation],
) -> Result<(String, Decimal)> {
    let lines: Vec<&str> = journal_text.lines().collect();
    let id_idx = find_id_line(&lines, tx_id)?;
    let end = block_end(&lines, id_idx);

    // Locate the category leg (expenses:* or income:*) — the posting that gets
    // replaced by the splits. Enforce exactly one — zero → NotFound, more-than-one
    // → ValidationError, so neither a transfer nor an already-split transaction
    // silently picks a side.
    let mut matches: Vec<(usize, Decimal)> = Vec::new();
    for (offset, line) in lines[id_idx..end].iter().enumerate() {
        if !is_posting_line(line) { continue; }
        // Strip any inline comment before splitting — the parser does the
        // same, and the category leg shouldn't have inline comments in practice,
        // but guarding here keeps us robust.
        let code_part = match line.find(';') {
            Some(i) => &line[..i],
            None    => line,
        };
        let parts: Vec<&str> = code_part.split_whitespace().collect();
        if parts.len() < 2 { continue; }
        let account = parts[0];
        if account.starts_with("expenses:") || account.starts_with("income:") {
            let amount_str = parts[1..].join("").replace(['$', ','], "");
            let amount = Decimal::from_str(&amount_str).map_err(|_| {
                GleanError::ParseError {
                    file: String::from("journal"),
                    line: (id_idx + offset) as u32,
                    message: format!("invalid offset amount: {}", parts[1..].join("")),
                }
            })?;
            matches.push((id_idx + offset, amount));
        }
    }

    if matches.is_empty() {
        return Err(GleanError::NotFound(format!(
            "Transaction {} has no expenses:/income: category leg to split \
             (a transfer between asset/liability accounts cannot be split)",
            tx_id
        )));
    }
    if matches.len() > 1 {
        return Err(GleanError::ValidationError(format!(
            "Transaction {} has multiple category legs ({}) — it is already a split; \
             refuse to split ambiguously, fix the journal by hand first",
            tx_id,
            matches.len()
        )));
    }
    let (offset_line_idx, offset_amount) = matches.into_iter().next().unwrap();

    // Decide the sign to apply to each split. Expense offset is positive;
    // income offset is negative. Splits are authored as positive amounts on
    // input — this is where we copy the offset's sign onto each of them.
    let split_sign_negative = offset_amount < Decimal::ZERO;

    // Build the new posting lines.
    let mut new_lines: Vec<String> = Vec::with_capacity(splits.len());
    for split in splits {
        let signed = if split_sign_negative { -split.amount } else { split.amount };
        let amount_str = format_amount(signed);
        let line = if split.tags.is_empty() {
            format!("    {:<43}  {}", split.account, amount_str)
        } else {
            format!(
                "    {:<43}  {}  ; {}",
                split.account,
                amount_str,
                split.tags.join(", ")
            )
        };
        new_lines.push(line);
    }

    // Splice: take everything before the offset line, then the new split lines,
    // then everything after (from offset_line_idx + 1 onward).
    let mut result: Vec<String> = Vec::with_capacity(lines.len() + splits.len());
    for line in &lines[..offset_line_idx] {
        result.push(line.to_string());
    }
    for line in new_lines {
        result.push(line);
    }
    for line in &lines[offset_line_idx + 1..] {
        result.push(line.to_string());
    }

    Ok((reassemble(result, journal_text.ends_with('\n')), offset_amount))
}

// ── void ────────────────────────────────────────────────────────────────────

/// Column-0 comment written directly above a voided block:
/// `; glean-void: YYYY-MM-DD <reason>`. hledger and glean's parser both skip
/// column-0 comments, so the marker and the block beneath it count for nothing.
pub const VOID_MARKER: &str = "; glean-void:";

/// The two-byte prefix that turns a journal line into a comment. The user's
/// hand-voided blocks use exactly this; matching them byte for byte is the point.
const VOID_PREFIX: &str = "; ";

/// True if `line` is a transaction header (`YYYY-MM-DD …`): a non-indented,
/// non-comment, non-`account` line whose 5th and 8th bytes are the date dashes.
/// Shared with `importer::batches` — one definition of "a block starts here".
pub(crate) fn is_header_line(line: &str) -> bool {
    let trimmed = line.trim_start();
    !line.starts_with(' ')
        && !line.starts_with('\t')
        && !line.is_empty()
        && !trimmed.starts_with(';')
        && !trimmed.starts_with("account ")
        && line.len() >= 10
        && line.as_bytes()[4] == b'-'
        && line.as_bytes()[7] == b'-'
}

/// End of the LIVE block starting at `header_idx`: the header's contiguous run
/// of indented (space- or tab-led), non-blank lines — hledger's actual posting
/// grammar. Not `block_end`, which stops only at a blank line, and not "the
/// next header": a column-0 line that is not a transaction at all — an
/// `account` directive, `P`/`commodity`/`include`, or a free comment — can
/// follow a transaction with no blank line between them, and `is_header_line`
/// deliberately excludes those. Stopping at "next header" instead of "next
/// non-indented line" let such a directive fall inside the voided range and
/// get `; `-prefixed, silently hiding it from hledger.
fn live_block_end(lines: &[&str], header_idx: usize) -> usize {
    let mut j = header_idx + 1;
    while j < lines.len() && (lines[j].starts_with(' ') || lines[j].starts_with('\t')) && !lines[j].trim().is_empty() {
        j += 1;
    }
    j
}

/// `line` with the void prefix removed. `;` alone (an empty line that was
/// prefixed) becomes the empty string.
///
/// `pub(crate)`: `importer::batches::strip_batch_from_journal_text` needs it
/// too, to test a voided posting line's *content* against a needle without
/// the leading `; ` masking a match, and to tell a voided block's stripped
/// lines apart from a hand comment that stays column-0 once unprefixed.
pub(crate) fn strip_void_prefix(line: &str) -> &str {
    line.strip_prefix(VOID_PREFIX)
        .or_else(|| line.strip_prefix(';'))
        .unwrap_or(line)
}

/// True if `line` is a commented-out transaction header: starts with `;` and,
/// under the prefix, is a header line. The marker line is not one (its text
/// after the prefix begins `glean-void:`).
fn is_voided_header(line: &str) -> bool {
    line.starts_with(';') && is_header_line(strip_void_prefix(line))
}

/// Index of the commented `; glean-id: <tx_id>` line — the voided form. A live
/// id line is indented, never column-0 `;`, so the two forms cannot collide.
fn find_voided_id_line(lines: &[&str], tx_id: Uuid) -> Option<usize> {
    let needle = format!("; glean-id: {}", tx_id);
    lines.iter().position(|l| l.starts_with(';') && l[1..].trim() == needle.as_str())
}

/// Walk up from a commented id line to its commented header. Every line on the
/// way must itself be commented; a live line means the id sits in a free
/// comment, not a voided block.
fn find_voided_header(lines: &[&str], id_idx: usize) -> Option<usize> {
    for i in (0..=id_idx).rev() {
        let line = lines[i];
        if !line.starts_with(';') { return None; }
        if is_voided_header(line) { return Some(i); }
    }
    None
}

/// End of the VOIDED block at `header_idx`: the header's contiguous run of
/// `;`-prefixed lines whose *stripped* form is indented and non-blank — the
/// voided mirror of `live_block_end`. A blank line, a hand-written free
/// comment that isn't part of the block (`; account expenses:groceries`),
/// the marker line, and the next voided header all fail that test once the
/// prefix comes off, because none of them look like an indented posting
/// line — so this one condition replaces the four separate stop-checks the
/// old version needed and, unlike them, also stops before a trailing free
/// comment glued directly to the block with no blank line.
fn voided_block_end(lines: &[&str], header_idx: usize) -> usize {
    let mut j = header_idx + 1;
    while j < lines.len() {
        let l = lines[j];
        if !l.starts_with(';') { break; }
        let stripped = strip_void_prefix(l);
        if stripped.trim().is_empty() { break; }
        if !(stripped.starts_with(' ') || stripped.starts_with('\t')) { break; }
        j += 1;
    }
    j
}

fn validate_reason(reason: &str) -> Result<&str> {
    let r = reason.trim();
    if r.is_empty() || r.contains('\n') || r.contains('\r') {
        return Err(GleanError::ValidationError(
            "void reason must be one non-empty line".into(),
        ));
    }
    Ok(r)
}

fn marker_line(date: NaiveDate, reason: &str) -> String {
    format!("{VOID_MARKER} {date} {reason}")
}

/// Comment out the transaction `tx_id` and write a marker above it: once
/// written, the block and its marker are both column-0 comments, which
/// hledger and glean's parser skip, so together they count for nothing.
pub fn void_transaction(
    journal_text: &str,
    tx_id: Uuid,
    date: NaiveDate,
    reason: &str,
    journal_path: &str,
) -> Result<String> {
    let reason = validate_reason(reason)?;
    let lines: Vec<&str> = journal_text.lines().collect();
    let id_idx = find_id_line(&lines, tx_id)?;
    let header_idx = find_header_line(&lines, id_idx).ok_or_else(|| GleanError::ParseError {
        file: journal_path.to_string(),
        line: (id_idx + 1) as u32,
        message: format!("No header line above glean-id for {}", tx_id),
    })?;
    let end = live_block_end(&lines, header_idx);

    let mut result: Vec<String> = Vec::with_capacity(lines.len() + 2);
    for (i, l) in lines.iter().enumerate() {
        if i == header_idx {
            // A stray marker already sitting above a live block is replaced,
            // not doubled.
            if let Some(prev) = result.last() {
                if prev.starts_with(VOID_MARKER) { result.pop(); }
            }
            result.push(marker_line(date, reason));
        }
        if i >= header_idx && i < end {
            result.push(format!("{VOID_PREFIX}{l}"));
        } else {
            result.push(l.to_string());
        }
        // The block ran straight into a live column-0 line — the next header,
        // an `account` directive, anything not indented — with no blank line
        // between them: keep the commented block visibly apart from it.
        if i + 1 == end && end < lines.len() {
            let next = lines[end];
            if !next.trim().is_empty() && !next.starts_with(' ') && !next.starts_with('\t') {
                result.push(String::new());
            }
        }
    }
    Ok(reassemble(result, journal_text.ends_with('\n')))
}

/// Reverse [`void_transaction`]: strip the prefix from the block and drop its
/// marker. Works on legacy blocks that have no marker — one the user
/// commented out by hand, with no `; glean-void:` line above it.
///
/// Not always a byte-exact inverse: when the void crossed an unseparated
/// boundary and inserted a blank line to keep the commented block visibly
/// apart from what followed, unvoid has no way to know that blank line wasn't
/// in the original text, so it leaves it in place.
pub fn unvoid_transaction(journal_text: &str, tx_id: Uuid, journal_path: &str) -> Result<String> {
    let lines: Vec<&str> = journal_text.lines().collect();
    let id_idx = match find_voided_id_line(&lines, tx_id) {
        Some(i) => i,
        None => {
            return Err(if find_id_line(&lines, tx_id).is_ok() {
                GleanError::ValidationError(format!("transaction {tx_id} is not voided"))
            } else {
                GleanError::NotFound(format!("Transaction {} not found in journal", tx_id))
            })
        }
    };
    let header_idx = find_voided_header(&lines, id_idx).ok_or_else(|| GleanError::ParseError {
        file: journal_path.to_string(),
        line: (id_idx + 1) as u32,
        message: format!("No commented header above voided glean-id for {}", tx_id),
    })?;
    let end = voided_block_end(&lines, header_idx);
    let has_marker = header_idx > 0 && lines[header_idx - 1].starts_with(VOID_MARKER);

    let mut result: Vec<String> = Vec::with_capacity(lines.len());
    for (i, l) in lines.iter().enumerate() {
        if has_marker && i == header_idx - 1 { continue; }
        if i >= header_idx && i < end {
            result.push(strip_void_prefix(l).to_string());
        } else {
            result.push(l.to_string());
        }
    }
    Ok(reassemble(result, journal_text.ends_with('\n')))
}

/// Give a legacy voided block (no marker) its marker. Refuses if one exists.
pub fn add_void_marker(
    journal_text: &str,
    tx_id: Uuid,
    date: NaiveDate,
    reason: &str,
    journal_path: &str,
) -> Result<String> {
    let reason = validate_reason(reason)?;
    let lines: Vec<&str> = journal_text.lines().collect();
    let id_idx = find_voided_id_line(&lines, tx_id)
        .ok_or_else(|| GleanError::NotFound(format!("voided transaction {tx_id} not found in journal")))?;
    let header_idx = find_voided_header(&lines, id_idx).ok_or_else(|| GleanError::ParseError {
        file: journal_path.to_string(),
        line: (id_idx + 1) as u32,
        message: format!("No commented header above voided glean-id for {}", tx_id),
    })?;
    if header_idx > 0 && lines[header_idx - 1].starts_with(VOID_MARKER) {
        return Err(GleanError::ValidationError(format!(
            "transaction {tx_id} already has a void marker"
        )));
    }
    let mut result: Vec<String> = lines.iter().map(|l| l.to_string()).collect();
    result.insert(header_idx, marker_line(date, reason));
    Ok(reassemble(result, journal_text.ends_with('\n')))
}

/// A voided block as found in journal text. `text` is the block with the
/// prefix removed — `parser::journal::parse_journal_str` reads it as one
/// transaction. `id` is `None` for a block that never carried a glean-id.
#[derive(Debug, Clone, PartialEq)]
pub struct VoidedBlock {
    pub id: Option<Uuid>,
    /// 0-based index of the commented header line.
    pub header_line: usize,
    /// True when the line directly above the header starts with
    /// `VOID_MARKER` — the same prefix test `add_void_marker` and
    /// `unvoid_transaction` use to decide a marker already exists. True even
    /// when that line's date fails to parse, so it can disagree with
    /// `marker.is_some()` on a hand-edited marker with a malformed date.
    pub marker_present: bool,
    /// The marker line above the header, parsed — `None` when there is no
    /// marker line (`marker_present` is false) or its date does not parse.
    pub marker: Option<VoidMarker>,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct VoidMarker {
    pub date: NaiveDate,
    pub reason: String,
}

fn parse_marker(line: &str) -> Option<VoidMarker> {
    let rest = line.strip_prefix(VOID_MARKER)?.trim_start();
    let (date_tok, reason) = split_first_token(rest);
    let date = NaiveDate::parse_from_str(date_tok, "%Y-%m-%d").ok()?;
    Some(VoidMarker { date, reason: reason.trim().to_string() })
}

/// Every voided block in `journal_text`, in file order. A marker is
/// associated with a block only when it sits directly above that block's
/// commented header — never one further up the file. Read-only.
pub fn find_voided(journal_text: &str) -> Vec<VoidedBlock> {
    let lines: Vec<&str> = journal_text.lines().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        if !is_voided_header(lines[i]) { i += 1; continue; }
        let end = voided_block_end(&lines, i);
        let stripped: Vec<&str> = lines[i..end].iter().map(|l| strip_void_prefix(l)).collect();
        let id = stripped.iter().find_map(|l| {
            l.trim().strip_prefix("; glean-id:").and_then(|v| v.trim().parse::<Uuid>().ok())
        });
        let marker_present = i > 0 && lines[i - 1].starts_with(VOID_MARKER);
        let marker = if marker_present { parse_marker(lines[i - 1]) } else { None };
        let mut text = stripped.join("\n");
        text.push('\n');
        out.push(VoidedBlock { id, header_line: i, marker_present, marker, text });
        i = end;
    }
    out
}
