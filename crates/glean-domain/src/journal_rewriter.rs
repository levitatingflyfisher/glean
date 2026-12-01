//! Lossless, CST-backed journal rewriter.
//!
//! Every mutation (`set_transaction_comment`, `set_transaction_flag`,
//! `append_posting_tags`, `remove_posting_tags`, `replace_posting_account`,
//! `replace_offset_with_splits`, `void_transaction`, `unvoid_transaction`,
//! `add_void_marker`, and composable `apply_tx_edits`) operates on the single
//! canonical [`crate::parser::cst::JournalDocument`] and emits minimal
//! byte-range splices via [`crate::parser::cst::apply_text_edits`].

use crate::error::{GleanError, Result};
use crate::validation::format_amount;
use crate::models::split::SplitAllocation;
use crate::parser::cst::{
    self, apply_text_edits, parse_document, split_first_token, JournalDocument, PostingNode,
    TextEdit, TxLineNode, TxNode,
};
use chrono::NaiveDate;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

pub use crate::parser::cst::{is_header_line, strip_void_prefix, VOID_MARKER};

const VOID_PREFIX: &str = "; ";

/// Composable unit-of-work patch for one transaction (`GL-06`).
///
/// Multiple edits against the same transaction (e.g. recategorize + review +
/// add tags + update notes) are validated upfront and applied in a single
/// atomic CST splice and a single `.glean/undo/` entry.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TransactionEdit {
    pub tx_id: Uuid,
    /// Optional `(old_account, new_account)` replacement.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub replace_account: Option<(String, String)>,
    /// Optional review state change (`Some(true)` -> `*`, `Some(false)` -> `!`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub set_reviewed: Option<bool>,
    /// Inline posting tags to append to every posting line.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub add_tags: Vec<String>,
    /// Inline posting tags to remove from every posting line.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub remove_tags: Vec<String>,
    /// Optional note update: `Some(Some(text))` sets/replaces `; glean-notes:`,
    /// `Some(None)` removes `; glean-notes:`, `None` leaves notes untouched.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub set_notes: Option<Option<String>>,
}

/// Locate a live transaction node in `doc` by explicit or content-derived UUID.
fn find_tx_node<'a>(doc: &'a JournalDocument, tx_id: Uuid) -> Result<&'a TxNode> {
    doc.find_tx(tx_id)
        .ok_or_else(|| GleanError::NotFound(format!("Transaction {} not found in journal", tx_id)))
}

/// Parse document with `source_file` and `id_key`; if `journal_text` contains a
/// transaction that only needs structural rewriting, use the canonical CST.
fn parse_for_edit(
    journal_text: &str,
    journal_path: &str,
    id_key: &str,
) -> Result<JournalDocument> {
    parse_document(journal_text, journal_path, id_key)
}

/// If a hand-written transaction has no explicit `; glean-id:` line yet, emit a
/// splice inserting `    ; glean-id: <resolved_id><eol>` right after the header
/// line so the transaction keeps its stable UUID across all future edits.
fn materialize_id_edit(node: &TxNode, eol: &str, header_has_eol: bool) -> Option<TextEdit> {
    if node.explicit_id.is_some() {
        return None;
    }
    let pos = node.header_full_span.end;
    let prefix = if header_has_eol { "" } else { eol };
    Some(TextEdit::new(
        pos..pos,
        format!("{prefix}    ; glean-id: {}{eol}", node.resolved_id),
    ))
}

/// Apply one or more [`TransactionEdit`]s targeting transactions inside a
/// single journal file in one lossless CST pass.
pub fn apply_tx_edits(
    journal_text: &str,
    edits: &[TransactionEdit],
    journal_path: &str,
    id_key: &str,
) -> Result<String> {
    if edits.is_empty() {
        return Ok(journal_text.to_string());
    }
    let mut current = journal_text.to_string();
    for edit in edits {
        current = apply_single_tx_edit(&current, edit, journal_path, id_key)?;
    }
    Ok(current)
}

fn apply_single_tx_edit(
    journal_text: &str,
    edit: &TransactionEdit,
    journal_path: &str,
    id_key: &str,
) -> Result<String> {
    let doc = parse_for_edit(journal_text, journal_path, id_key)?;
    let node = find_tx_node(&doc, edit.tx_id)?;
    let eol = doc.eol;
    let mut splices: Vec<TextEdit> = Vec::new();
    let mut any_mutation = false;

    // 1. Header flag (`set_reviewed`) + keep any `; glean-reviewed:` comment in sync.
    if let Some(reviewed) = edit.set_reviewed {
        let new_flag = if reviewed { "*" } else { "!" };
        let new_bool = if reviewed { "true" } else { "false" };

        let flag_changed = match (node.flag, &node.flag_span) {
            (Some(existing), Some(span)) => {
                if existing.to_string() != new_flag {
                    splices.push(TextEdit::new(span.clone(), new_flag));
                    true
                } else {
                    false
                }
            }
            // Flagless hledger header (`2026-01-05 Coffee`): insert ` *` or ` !`
            // immediately after the date token, leaving the payee untouched.
            _ => {
                let insert_at = node.date_span.end;
                splices.push(TextEdit::new(insert_at..insert_at, format!(" {new_flag}")));
                true
            }
        };

        let mut comment_changed = false;
        for line in &node.lines {
            if let TxLineNode::GleanMeta {
                key,
                value,
                leading_token_span,
                ..
            } = line
            {
                if key == "reviewed" {
                    let states = value == "true";
                    let current_tok = &journal_text[leading_token_span.clone()];
                    if states != reviewed && current_tok != new_bool {
                        splices.push(TextEdit::new(leading_token_span.clone(), new_bool));
                        comment_changed = true;
                    }
                }
            }
        }
        if flag_changed || comment_changed {
            any_mutation = true;
        }
    }

    // 2. Notes (`set_notes`).
    let mut insert_after_header_or_id: Vec<String> = Vec::new();
    if let Some(ref note_opt) = edit.set_notes {
        let existing_note = node.lines.iter().find_map(|l| match l {
            TxLineNode::GleanMeta {
                key,
                full_span,
                text_span,
                ..
            } if key == "notes" => Some((full_span.clone(), text_span.clone())),
            _ => None,
        });
        match note_opt {
            Some(new_note) => {
                let rendered = format!("    ; glean-notes: {}", new_note);
                if let Some((_, text_span)) = existing_note {
                    if &journal_text[text_span.clone()] != rendered {
                        splices.push(TextEdit::new(text_span, rendered));
                        any_mutation = true;
                    }
                } else {
                    insert_after_header_or_id.push(format!("{rendered}{eol}"));
                    any_mutation = true;
                }
            }
            None => {
                if let Some((full_span, _)) = existing_note {
                    splices.push(TextEdit::new(full_span, String::new()));
                    any_mutation = true;
                }
            }
        }
    }

    // 3. Posting transformations: account replacement + add_tags + remove_tags
    // combined per posting line so a single posting receives at most one splice.
    let target_posting_idx: Option<usize> = if let Some((ref old_acct, _)) = edit.replace_account {
        let idx = node
            .lines
            .iter()
            .enumerate()
            .find_map(|(i, l)| match l {
                TxLineNode::Posting(p) if p.account == *old_acct => Some(i),
                _ => None,
            })
            .ok_or_else(|| {
                GleanError::NotFound(format!(
                    "Account '{}' not found in transaction {}",
                    old_acct, edit.tx_id
                ))
            })?;
        Some(idx)
    } else {
        None
    };

    let doomed_tags: Vec<&str> = edit
        .remove_tags
        .iter()
        .map(|t| t.trim())
        .filter(|t| !t.is_empty())
        .collect();
    let add_tags: Vec<&str> = edit
        .add_tags
        .iter()
        .map(|t| t.trim())
        .filter(|t| !t.is_empty())
        .collect();

    for (line_idx, line) in node.lines.iter().enumerate() {
        let TxLineNode::Posting(p) = line else {
            continue;
        };
        let orig = &journal_text[p.text_span.clone()];
        let mut updated = orig.to_string();

        if target_posting_idx == Some(line_idx) {
            if let Some((_, ref new_acct)) = edit.replace_account {
                updated = rewrite_posting_account(&updated, new_acct);
            }
        }
        if !doomed_tags.is_empty() {
            if let Some(stripped) = remove_tags_from_posting_line(&updated, &doomed_tags) {
                updated = stripped;
            }
        }
        if !add_tags.is_empty() {
            updated = append_tags_to_posting_line(&updated, &add_tags);
        }

        if updated != orig {
            splices.push(TextEdit::new(p.text_span.clone(), updated));
            any_mutation = true;
        }
    }

    // Materialize `; glean-id:` if we mutated a hand-written transaction without one.
    if any_mutation && node.explicit_id.is_none() {
        let header_has_eol = node.header_full_span.end > node.header_text_span.end;
        let prefix = if header_has_eol { "" } else { eol };
        let mut inserted = format!("{prefix}    ; glean-id: {}{eol}", node.resolved_id);
        for extra in &insert_after_header_or_id {
            inserted.push_str(extra);
        }
        let pos = node.header_full_span.end;
        splices.push(TextEdit::new(pos..pos, inserted));
    } else if !insert_after_header_or_id.is_empty() {
        let anchor = node
            .id_line_span
            .as_ref()
            .map(|s| s.end)
            .unwrap_or(node.header_full_span.end);
        let needs_leading_eol = anchor == journal_text.len() && !journal_text.ends_with('\n');
        let prefix = if needs_leading_eol { eol } else { "" };
        splices.push(TextEdit::new(
            anchor..anchor,
            format!("{prefix}{}", insert_after_header_or_id.concat()),
        ));
    }

    if !any_mutation {
        return Ok(journal_text.to_string());
    }

    apply_text_edits(journal_text, splices)
}

/// Insert or replace a `; key: value` comment in the target transaction block.
pub fn set_transaction_comment(
    journal_text: &str,
    tx_id: Uuid,
    key: &str,
    value: &str,
) -> Result<String> {
    set_transaction_comment_with_key(journal_text, tx_id, key, value, "journal", "")
}

pub fn set_transaction_comment_with_key(
    journal_text: &str,
    tx_id: Uuid,
    key: &str,
    value: &str,
    journal_path: &str,
    id_key: &str,
) -> Result<String> {
    let doc = parse_for_edit(journal_text, journal_path, id_key)?;
    let node = find_tx_node(&doc, tx_id)?;
    let eol = doc.eol;
    let new_comment = format!("    ; {}: {}", key, value);
    let prefix = format!("; {}:", key);

    let mut splices = Vec::new();
    let existing = node.lines.iter().find_map(|l| match l {
        TxLineNode::GleanMeta { text_span, .. } | TxLineNode::Comment { text_span, .. }
            if journal_text[text_span.clone()].trim_start().starts_with(&prefix) =>
        {
            Some(text_span.clone())
        }
        _ => None,
    });

    if let Some(span) = existing {
        if &journal_text[span.clone()] != new_comment {
            splices.push(TextEdit::new(span, new_comment));
        }
        if node.explicit_id.is_none() {
            let header_has_eol = node.header_full_span.end > node.header_text_span.end;
            if let Some(id_edit) = materialize_id_edit(node, eol, header_has_eol) {
                splices.push(id_edit);
            }
        }
    } else if node.explicit_id.is_none() {
        let header_has_eol = node.header_full_span.end > node.header_text_span.end;
        let leading = if header_has_eol { "" } else { eol };
        let pos = node.header_full_span.end;
        splices.push(TextEdit::new(
            pos..pos,
            format!("{leading}    ; glean-id: {}{eol}{new_comment}{eol}", node.resolved_id),
        ));
    } else {
        let pos = node.id_line_span.as_ref().unwrap().end;
        let needs_leading = pos == journal_text.len() && !journal_text.ends_with('\n');
        let leading = if needs_leading { eol } else { "" };
        splices.push(TextEdit::new(pos..pos, format!("{leading}{new_comment}{eol}")));
    }

    apply_text_edits(journal_text, splices)
}

/// Change (or insert) the transaction flag (`!` <-> `*`) in the header line,
/// keeping any `; glean-reviewed:` comment in step.
pub fn set_transaction_flag(
    journal_text: &str,
    tx_id: Uuid,
    reviewed: bool,
    journal_path: &str,
) -> Result<String> {
    set_transaction_flag_with_key(journal_text, tx_id, reviewed, journal_path, "")
}

pub fn set_transaction_flag_with_key(
    journal_text: &str,
    tx_id: Uuid,
    reviewed: bool,
    journal_path: &str,
    id_key: &str,
) -> Result<String> {
    let edit = TransactionEdit {
        tx_id,
        set_reviewed: Some(reviewed),
        ..Default::default()
    };
    apply_single_tx_edit(journal_text, &edit, journal_path, id_key)
}

/// Append `tags` to every posting line of the transaction identified by `tx_id`.
pub fn append_posting_tags(
    journal_text: &str,
    tx_id: Uuid,
    tags: &[String],
) -> Result<String> {
    append_posting_tags_with_key(journal_text, tx_id, tags, "journal", "")
}

pub fn append_posting_tags_with_key(
    journal_text: &str,
    tx_id: Uuid,
    tags: &[String],
    journal_path: &str,
    id_key: &str,
) -> Result<String> {
    if tags.is_empty() {
        return Ok(journal_text.to_string());
    }
    let edit = TransactionEdit {
        tx_id,
        add_tags: tags.to_vec(),
        ..Default::default()
    };
    apply_single_tx_edit(journal_text, &edit, journal_path, id_key)
}

/// Remove inline tags from every posting of the given transaction.
pub fn remove_posting_tags(
    journal_text: &str,
    tx_id: Uuid,
    tags: &[String],
) -> Result<String> {
    remove_posting_tags_with_key(journal_text, tx_id, tags, "journal", "")
}

pub fn remove_posting_tags_with_key(
    journal_text: &str,
    tx_id: Uuid,
    tags: &[String],
    journal_path: &str,
    id_key: &str,
) -> Result<String> {
    let doc = parse_for_edit(journal_text, journal_path, id_key)?;
    let _ = find_tx_node(&doc, tx_id)?;
    if tags.is_empty() {
        return Ok(journal_text.to_string());
    }
    let edit = TransactionEdit {
        tx_id,
        remove_tags: tags.to_vec(),
        ..Default::default()
    };
    apply_single_tx_edit(journal_text, &edit, journal_path, id_key)
}

/// Replace `old_account` with `new_account` in a posting within the target block.
pub fn replace_posting_account(
    journal_text: &str,
    tx_id: Uuid,
    old_account: &str,
    new_account: &str,
) -> Result<String> {
    replace_posting_account_with_key(journal_text, tx_id, old_account, new_account, "journal", "")
}

pub fn replace_posting_account_with_key(
    journal_text: &str,
    tx_id: Uuid,
    old_account: &str,
    new_account: &str,
    journal_path: &str,
    id_key: &str,
) -> Result<String> {
    let edit = TransactionEdit {
        tx_id,
        replace_account: Some((old_account.to_string(), new_account.to_string())),
        ..Default::default()
    };
    apply_single_tx_edit(journal_text, &edit, journal_path, id_key)
}

fn rewrite_posting_account(line: &str, new_account: &str) -> String {
    let (code_part, comment_suffix) = match line.find(';') {
        Some(i) => (line[..i].trim_end(), &line[i..]),
        None => (line.trim_end(), ""),
    };
    let mut tokens = code_part.split_whitespace();
    tokens.next();
    let amount_str = tokens.collect::<Vec<&str>>().join(" ");
    let elided = amount_str.is_empty();

    match (elided, comment_suffix.is_empty()) {
        (true, true) => format!("    {}", new_account),
        (true, false) => format!("    {}  {}", new_account, comment_suffix),
        (false, true) => format!("    {:<43}  {}", new_account, amount_str),
        (false, false) => format!("    {:<43}  {}  {}", new_account, amount_str, comment_suffix),
    }
}

fn append_tags_to_posting_line(line: &str, new_tags: &[&str]) -> String {
    let (code_part, existing_tags_str) = match line.find(';') {
        Some(i) => (line[..i].trim_end().to_string(), line[i + 1..].to_string()),
        None => (line.to_string(), String::new()),
    };

    let mut tag_list: Vec<String> = existing_tags_str
        .split(',')
        .map(|t| t.trim().to_string())
        .filter(|t| !t.is_empty())
        .collect();

    for tag in new_tags {
        let t = tag.trim().to_string();
        if t.is_empty() {
            continue;
        }
        if !tag_list.iter().any(|existing| existing == &t) {
            tag_list.push(t);
        }
    }

    if tag_list.is_empty() {
        return code_part;
    }
    format!("{}  ; {}", code_part, tag_list.join(", "))
}

fn remove_tags_from_posting_line(line: &str, doomed: &[&str]) -> Option<String> {
    let i = line.find(';')?;
    let comment = &line[i + 1..];
    if comment.trim().starts_with("glean-") {
        return None;
    }
    let existing: Vec<&str> = comment
        .split(',')
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .collect();
    if !existing.iter().any(|t| doomed.contains(t)) {
        return None;
    }
    let kept: Vec<&str> = existing
        .into_iter()
        .filter(|t| !doomed.contains(t))
        .collect();
    let code_part = line[..i].trim_end();
    if kept.is_empty() {
        Some(code_part.to_string())
    } else {
        Some(format!("{}  ; {}", code_part, kept.join(", ")))
    }
}

/// Replace the single category leg (`expenses:*` or `income:*`) of `tx_id` with
/// N split postings, using the CST's parsed/auto-balanced amount (so even an
/// elided category leg works cleanly).
pub fn replace_offset_with_splits(
    journal_text: &str,
    tx_id: Uuid,
    splits: &[SplitAllocation],
) -> Result<(String, Decimal)> {
    replace_offset_with_splits_with_key(journal_text, tx_id, splits, "journal", "")
}

pub fn replace_offset_with_splits_with_key(
    journal_text: &str,
    tx_id: Uuid,
    splits: &[SplitAllocation],
    journal_path: &str,
    id_key: &str,
) -> Result<(String, Decimal)> {
    let doc = parse_for_edit(journal_text, journal_path, id_key)?;
    let node = find_tx_node(&doc, tx_id)?;
    let eol = doc.eol;

    // Pair each CST PostingNode with its resolved amount from `node.transaction.postings`.
    let explicit_sum: Decimal = node
        .lines
        .iter()
        .filter_map(|l| match l {
            TxLineNode::Posting(p) => p.amount,
            _ => None,
        })
        .sum();

    let mut matches: Vec<(&PostingNode, Decimal)> = Vec::new();
    for line in &node.lines {
        let TxLineNode::Posting(p) = line else {
            continue;
        };
        if p.account.starts_with("expenses:") || p.account.starts_with("income:") {
            let resolved_amount = p.amount.unwrap_or(-explicit_sum);
            matches.push((p, resolved_amount));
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
            "Transaction {} has multiple category legs ({}) - it is already a split; \
             refuse to split ambiguously, fix the journal by hand first",
            tx_id,
            matches.len()
        )));
    }
    let (posting_node, offset_amount) = matches.into_iter().next().unwrap();
    let split_sign_negative = offset_amount < Decimal::ZERO;

    let mut new_block = String::new();
    let has_eol = posting_node.full_span.end > posting_node.text_span.end;
    for (idx, split) in splits.iter().enumerate() {
        let signed = if split_sign_negative {
            -split.amount
        } else {
            split.amount
        };
        let amount_str = format_amount(signed);
        if split.tags.is_empty() {
            new_block.push_str(&format!("    {:<43}  {}", split.account, amount_str));
        } else {
            new_block.push_str(&format!(
                "    {:<43}  {}  ; {}",
                split.account,
                amount_str,
                split.tags.join(", ")
            ));
        }
        if idx + 1 < splits.len() || has_eol {
            new_block.push_str(eol);
        }
    }

    let mut splices = vec![TextEdit::new(posting_node.full_span.clone(), new_block)];
    if node.explicit_id.is_none() {
        let header_has_eol = node.header_full_span.end > node.header_text_span.end;
        if let Some(id_edit) = materialize_id_edit(node, eol, header_has_eol) {
            splices.push(id_edit);
        }
    }

    let updated = apply_text_edits(journal_text, splices)?;
    Ok((updated, offset_amount))
}

// ── void ────────────────────────────────────────────────────────────────────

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

/// Comment out the transaction `tx_id` and write a `; glean-void:` marker above it.
pub fn void_transaction(
    journal_text: &str,
    tx_id: Uuid,
    date: NaiveDate,
    reason: &str,
    journal_path: &str,
) -> Result<String> {
    void_transaction_with_key(journal_text, tx_id, date, reason, journal_path, "")
}

pub fn void_transaction_with_key(
    journal_text: &str,
    tx_id: Uuid,
    date: NaiveDate,
    reason: &str,
    journal_path: &str,
    id_key: &str,
) -> Result<String> {
    let reason = validate_reason(reason)?;
    let doc = parse_for_edit(journal_text, journal_path, id_key)?;
    let node = find_tx_node(&doc, tx_id)?;
    let eol = doc.eol;

    // If a stray `; glean-void:` marker sits directly above the live header, replace it.
    let raw_lines = cst::split_raw_lines(journal_text);
    let replace_start = if node.header_line_idx > 0
        && raw_lines[node.header_line_idx - 1].text.starts_with(VOID_MARKER)
    {
        raw_lines[node.header_line_idx - 1].full_span.start
    } else {
        node.full_span.start
    };

    let mut replacement = format!("{}{eol}", marker_line(date, reason));
    for idx in node.header_line_idx..node.end_line_idx {
        let rl = &raw_lines[idx];
        replacement.push_str(VOID_PREFIX);
        replacement.push_str(rl.text);
        replacement.push_str(rl.eol);
        if idx == node.header_line_idx && node.explicit_id.is_none() {
            if rl.eol.is_empty() {
                replacement.push_str(eol);
            }
            replacement.push_str(&format!("{VOID_PREFIX}    ; glean-id: {}{eol}", node.resolved_id));
        }
    }

    // If the live block ran straight into a live column-0 line with no blank line
    // between them, insert a blank separator so the voided block stays distinct.
    if node.end_line_idx < raw_lines.len() {
        let next = raw_lines[node.end_line_idx].text;
        if !next.trim().is_empty() && !next.starts_with(' ') && !next.starts_with('\t') {
            if !replacement.ends_with('\n') {
                replacement.push_str(eol);
            }
            replacement.push_str(eol);
        }
    }

    apply_text_edits(
        journal_text,
        vec![TextEdit::new(replace_start..node.full_span.end, replacement)],
    )
}

/// Reverse [`void_transaction`]: strip the prefix from the block and drop its marker.
pub fn unvoid_transaction(journal_text: &str, tx_id: Uuid, journal_path: &str) -> Result<String> {
    let raw_lines = cst::split_raw_lines(journal_text);
    let voided_list = find_voided_nodes_lenient(journal_text);

    let Some(vnode) = voided_list.into_iter().find(|v| v.explicit_id == Some(tx_id)) else {
        // Distinguish "already live" from "not found".
        if let Ok(doc) = parse_for_edit(journal_text, journal_path, "") {
            if doc.find_tx(tx_id).is_some() {
                return Err(GleanError::ValidationError(format!(
                    "transaction {tx_id} is not voided"
                )));
            }
        }
        return Err(GleanError::NotFound(format!(
            "Transaction {} not found in journal",
            tx_id
        )));
    };

    let mut unvoided = String::new();
    for line_span in &vnode.line_spans {
        let slice = &journal_text[line_span.clone()];
        let (text, line_eol) = if let Some(t) = slice.strip_suffix("\r\n") {
            (t, "\r\n")
        } else if let Some(t) = slice.strip_suffix('\n') {
            (t, "\n")
        } else {
            (slice, "")
        };
        unvoided.push_str(strip_void_prefix(text));
        unvoided.push_str(line_eol);
    }
    let _ = raw_lines;

    apply_text_edits(
        journal_text,
        vec![TextEdit::new(vnode.full_span, unvoided)],
    )
}

/// Give a legacy voided block (no marker) its marker. Refuses if one exists.
pub fn add_void_marker(
    journal_text: &str,
    tx_id: Uuid,
    date: NaiveDate,
    reason: &str,
    _journal_path: &str,
) -> Result<String> {
    let reason = validate_reason(reason)?;
    let eol = cst::dominant_eol(journal_text);
    let voided_list = find_voided_nodes_lenient(journal_text);
    let vnode = voided_list
        .into_iter()
        .find(|v| v.explicit_id == Some(tx_id))
        .ok_or_else(|| {
            GleanError::NotFound(format!("voided transaction {tx_id} not found in journal"))
        })?;
    if vnode.marker_span.is_some() {
        return Err(GleanError::ValidationError(format!(
            "transaction {tx_id} already has a void marker"
        )));
    }
    let pos = vnode.body_span.start;
    apply_text_edits(
        journal_text,
        vec![TextEdit::new(pos..pos, format!("{}{eol}", marker_line(date, reason)))],
    )
}

/// A voided block as found in journal text.
#[derive(Debug, Clone, PartialEq)]
pub struct VoidedBlock {
    pub id: Option<Uuid>,
    /// 0-based index of the commented header line.
    pub header_line: usize,
    pub marker_present: bool,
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
    Some(VoidMarker {
        date,
        reason: reason.trim().to_string(),
    })
}

/// Find voided blocks using the canonical CST voided-block grammar even if a
/// file contains unrelated hand-written lines that fail strict transaction validation.
fn find_voided_nodes_lenient(journal_text: &str) -> Vec<cst::VoidedTxNode> {
    if let Ok(doc) = parse_document(journal_text, "journal", "") {
        return doc.voided_transactions().cloned().collect();
    }
    // Fallback scanner using the exact same CST voided-line helpers if an
    // unrelated live transaction in the file has a syntax error.
    let raw_lines = cst::split_raw_lines(journal_text);
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < raw_lines.len() {
        let text = raw_lines[i].text;
        let (marker_idx, header_idx) = if text.starts_with(VOID_MARKER)
            && i + 1 < raw_lines.len()
            && cst::is_voided_header_line(raw_lines[i + 1].text)
        {
            (Some(i), i + 1)
        } else if cst::is_voided_header_line(text) {
            (None, i)
        } else {
            i += 1;
            continue;
        };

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
            if stripped.starts_with(' ') || stripped.starts_with('\t') {
                last_body = j;
                j += 1;
                continue;
            }
            if stripped.starts_with(';')
                && !cst::is_voided_header_line(l)
                && !l.starts_with(VOID_MARKER)
            {
                j += 1;
                continue;
            }
            break;
        }
        let end_idx = last_body + 1;
        let anchor_idx = marker_idx.unwrap_or(header_idx);
        let stripped_header = strip_void_prefix(raw_lines[header_idx].text);
        let (date_tok, after_date) = split_first_token(stripped_header);
        let date = NaiveDate::parse_from_str(date_tok, "%Y-%m-%d").unwrap_or_default();
        let (second, after_second) = split_first_token(after_date);
        let rest = match second {
            "*" | "!" => after_second,
            _ => after_date,
        };
        let payee = rest
            .split(';')
            .next()
            .unwrap_or(rest)
            .trim_end()
            .to_string();

        let mut explicit_id = None;
        let mut import_batch = None;
        let mut line_spans = Vec::with_capacity(end_idx - header_idx);
        for idx in header_idx..end_idx {
            line_spans.push(raw_lines[idx].full_span.clone());
            if idx > header_idx {
                let stripped = strip_void_prefix(raw_lines[idx].text);
                if let Some(meta) = crate::parser::metadata::parse_glean_comment(stripped) {
                    match meta {
                        crate::parser::metadata::GleanMeta::Id(u) => explicit_id = Some(u),
                        crate::parser::metadata::GleanMeta::ImportBatch(b) => {
                            import_batch = Some(b)
                        }
                        _ => {}
                    }
                }
            }
        }
        let full_start = raw_lines[anchor_idx].full_span.start;
        let full_end = raw_lines[end_idx - 1].full_span.end;
        out.push(cst::VoidedTxNode {
            full_span: full_start..full_end,
            attached_leading_start: full_start,
            trailing_blank_span: full_end..full_end,
            marker_span: marker_idx.map(|m| raw_lines[m].full_span.clone()),
            marker_text: marker_idx.map(|m| raw_lines[m].text.to_string()),
            body_span: raw_lines[header_idx].full_span.start..full_end,
            header_line: raw_lines[header_idx].line_num,
            date,
            payee,
            explicit_id,
            import_batch,
            line_spans,
        });
        i = end_idx;
    }
    out
}

/// Every voided block in `journal_text`, in file order.
pub fn find_voided(journal_text: &str) -> Vec<VoidedBlock> {
    find_voided_nodes_lenient(journal_text)
        .into_iter()
        .map(|v| {
            let marker_present = v.marker_span.is_some();
            let marker = v.marker_text.as_deref().and_then(parse_marker);
            let mut stripped_lines = Vec::with_capacity(v.line_spans.len());
            for span in &v.line_spans {
                let raw = &journal_text[span.clone()];
                let bare = raw.trim_end_matches(['\r', '\n']);
                stripped_lines.push(strip_void_prefix(bare));
            }
            let mut text = stripped_lines.join("\n");
            text.push('\n');
            VoidedBlock {
                id: v.explicit_id,
                header_line: (v.header_line as usize).saturating_sub(1),
                marker_present,
                marker,
                text,
            }
        })
        .collect()
}
