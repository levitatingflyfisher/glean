use crate::error::{GleanError, Result};
use crate::importer::writer::format_amount;
use crate::models::split::SplitAllocation;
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

/// Change the transaction flag (`!` ↔ `*`) in the header line.
///
/// The header is always the line immediately above `; glean-id:`.
/// Format: `YYYY-MM-DD ! Payee` or `YYYY-MM-DD * Payee`.
///
/// Idempotent: setting the flag to the state it already holds is a no-op success
/// (e.g. re-reviewing, or splitting an already-reviewed transaction). Only a
/// header carrying neither flag is rejected as malformed.
pub fn set_transaction_flag(
    journal_text: &str,
    tx_id: Uuid,
    reviewed: bool,
) -> Result<String> {
    let lines: Vec<&str> = journal_text.lines().collect();
    let id_idx = find_id_line(&lines, tx_id)?;
    let header_idx = find_header_line(&lines, id_idx).ok_or_else(|| GleanError::ParseError {
        file: String::from("journal"),
        line: 0,
        message: format!("No header line above glean-id for {}", tx_id),
    })?;
    let (old_flag, new_flag) = if reviewed { ("!", "*") } else { ("*", "!") };
    // Replace the first ` ! ` or ` * ` occurrence — the flag is always
    // surrounded by spaces and appears before the payee.
    let new_header = lines[header_idx].replacen(
        &format!(" {} ", old_flag),
        &format!(" {} ", new_flag),
        1,
    );
    if new_header == lines[header_idx] {
        // No `old_flag` to flip. If the header already carries the desired
        // `new_flag`, this is a harmless no-op — return the text unchanged so
        // callers (e.g. splitting an already-reviewed transaction) succeed.
        if lines[header_idx].contains(&format!(" {} ", new_flag)) {
            return Ok(journal_text.to_string());
        }
        return Err(GleanError::ParseError {
            file: String::from("journal"),
            line: header_idx as u32,
            message: format!(
                "Transaction {} header has neither '!' nor '*' flag: {}",
                tx_id, lines[header_idx]
            ),
        });
    }
    let mut result: Vec<String> = lines.iter().map(|l| l.to_string()).collect();
    result[header_idx] = new_header;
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
fn is_posting_line(line: &str) -> bool {
    (line.starts_with("    ") || line.starts_with('\t'))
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

/// Replace `old_account` with `new_account` in a posting within the target block.
///
/// Posting line format: `    {account:<44} {amount}[  ; inline-tags]`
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

    // Find the posting line: starts with 4 spaces (not a comment), account matches.
    let posting_offset = lines[id_idx..end].iter().position(|l| {
        l.starts_with("    ")
            && !l.trim_start().starts_with(';')
            && l.split_whitespace().next() == Some(old_account)
    });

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
    let amount_str = code_part
        .rsplit_once(' ')
        .map(|(_, amt)| amt)
        .unwrap_or("");

    let new_line = if comment_suffix.is_empty() {
        format!("    {:<44} {}", new_account, amount_str)
    } else {
        format!("    {:<44} {}  {}", new_account, amount_str, comment_suffix)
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
            format!("    {:<44} {}", split.account, amount_str)
        } else {
            format!(
                "    {:<44} {}  ; {}",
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
