use glean_core::journal_rewriter::{
    append_posting_tags, replace_posting_account, set_transaction_comment, set_transaction_flag,
};
use uuid::Uuid;

// Two-transaction journal: first is unreviewed (!), second is reviewed (*)
// Posting lines use 44-character account field alignment: `    {account:<44} {amount}`
const JOURNAL: &str = "\
2026-03-05 ! Grocermart Wholesale
    ; glean-id: 00000000-0000-4000-a000-000000000001
    ; glean-import-source: chase-sapphire-csv
    expenses:uncategorized                       $125.50
    liabilities:credit:chase-sapphire            -$125.50

2026-03-10 * Acme Payroll
    ; glean-id: 00000000-0000-4000-a000-000000000002
    assets:checking:chase                        $5000.00
    income:salary                                -$5000.00
";

fn uuid1() -> Uuid {
    "00000000-0000-4000-a000-000000000001".parse().unwrap()
}
fn uuid2() -> Uuid {
    "00000000-0000-4000-a000-000000000002".parse().unwrap()
}

// ── set_transaction_comment ────────────────────────────────────────────────

#[test]
fn set_comment_inserts_new_key_after_glean_id() {
    let result = set_transaction_comment(
        JOURNAL, uuid1(), "glean-transfer-pair", "aaaa-bbbb",
    )
    .unwrap();
    assert!(result.contains("    ; glean-transfer-pair: aaaa-bbbb"));
    let lines: Vec<&str> = result.lines().collect();
    let id_idx = lines.iter().position(|l| l.contains("glean-id:")).unwrap();
    let pair_idx = lines.iter().position(|l| l.contains("glean-transfer-pair:")).unwrap();
    assert_eq!(pair_idx, id_idx + 1, "pair comment must be immediately after glean-id");
}

#[test]
fn set_comment_replaces_existing_key_in_place() {
    let journal = "\
2026-03-05 ! Grocermart Wholesale
    ; glean-id: 00000000-0000-4000-a000-000000000001
    ; glean-transfer-pair: old-value
    expenses:uncategorized               $125.50
    liabilities:credit:chase-sapphire  -$125.50
";
    let result = set_transaction_comment(journal, uuid1(), "glean-transfer-pair", "new-value").unwrap();
    assert!(result.contains("    ; glean-transfer-pair: new-value"));
    assert!(!result.contains("old-value"));
    // Should not have duplicated the key
    assert_eq!(result.matches("glean-transfer-pair").count(), 1);
}

#[test]
fn set_comment_only_modifies_target_transaction() {
    let result = set_transaction_comment(JOURNAL, uuid2(), "glean-note", "hello").unwrap();
    // Note must appear AFTER uuid2's glean-id line
    let lines: Vec<&str> = result.lines().collect();
    let id2_idx = lines.iter().position(|l| l.contains("000000000002")).unwrap();
    let note_idx = lines.iter().position(|l| l.contains("glean-note")).unwrap();
    assert!(note_idx > id2_idx, "note must be in the second transaction block");
    // uuid1's block must be unchanged
    let before: Vec<&str> = result.lines().take(id2_idx).collect();
    assert!(!before.iter().any(|l| l.contains("glean-note")));
}

#[test]
fn set_comment_unknown_uuid_returns_err() {
    let bad: Uuid = "ffffffff-ffff-4fff-bfff-ffffffffffff".parse().unwrap();
    assert!(set_transaction_comment(JOURNAL, bad, "key", "value").is_err());
}

#[test]
fn set_comment_on_last_transaction_no_trailing_blank() {
    // Journal with no trailing blank line after the last transaction (EOF path)
    let journal = "\
2026-03-10 * Acme Payroll
    ; glean-id: 00000000-0000-4000-a000-000000000002
    assets:checking:chase                        $5000.00
    income:salary                                -$5000.00";  // No trailing newline
    let uuid2: Uuid = "00000000-0000-4000-a000-000000000002".parse().unwrap();
    let result = set_transaction_comment(journal, uuid2, "glean-note", "hello").unwrap();
    assert!(result.contains("    ; glean-note: hello"));
}

// ── set_transaction_flag ──────────────────────────────────────────────────

#[test]
fn set_flag_pending_becomes_reviewed() {
    let result = set_transaction_flag(JOURNAL, uuid1(), true).unwrap();
    assert!(result.contains("2026-03-05 * Grocermart Wholesale"));
    assert!(!result.contains("2026-03-05 ! Grocermart Wholesale"));
}

#[test]
fn set_flag_does_not_touch_other_transaction() {
    let result = set_transaction_flag(JOURNAL, uuid1(), true).unwrap();
    // uuid2 was already reviewed; ensure its line is unchanged
    assert!(result.contains("2026-03-10 * Acme Payroll"));
}

#[test]
fn set_flag_unknown_uuid_returns_err() {
    let bad: Uuid = "ffffffff-ffff-4fff-bfff-ffffffffffff".parse().unwrap();
    assert!(set_transaction_flag(JOURNAL, bad, true).is_err());
}

#[test]
fn set_flag_star_to_pending() {
    // uuid2 is the reviewed (*) transaction — verify that reviewed: false changes * to !
    let result = set_transaction_flag(JOURNAL, uuid2(), false).unwrap();
    assert!(result.contains("2026-03-10 ! Acme Payroll"));
    assert!(!result.contains("2026-03-10 * Acme Payroll"));
}

#[test]
fn set_flag_already_reviewed_is_idempotent() {
    // uuid2 is already reviewed (*). Setting reviewed=true again must be a no-op
    // success, not an error — this is what lets an already-reviewed transaction be
    // split (the splitter re-asserts the reviewed flag). Review is not one-way.
    let result = set_transaction_flag(JOURNAL, uuid2(), true).unwrap();
    assert!(result.contains("2026-03-10 * Acme Payroll"));
    assert!(!result.contains("2026-03-10 ! Acme Payroll"));
}

#[test]
fn set_flag_already_pending_is_idempotent() {
    // uuid1 is already pending (!). Setting reviewed=false again is a no-op success.
    let result = set_transaction_flag(JOURNAL, uuid1(), false).unwrap();
    assert!(result.contains("2026-03-05 ! Grocermart Wholesale"));
    assert!(!result.contains("2026-03-05 * Grocermart Wholesale"));
}

#[test]
fn set_flag_returns_err_when_header_has_no_flag() {
    // Header with no flag character — replacen returns unchanged, must be an error
    let journal = "\
2026-03-05 Grocermart Wholesale
    ; glean-id: 00000000-0000-4000-a000-000000000001
    expenses:uncategorized                       $125.50
    liabilities:credit:chase-sapphire            -$125.50
";
    assert!(set_transaction_flag(journal, uuid1(), true).is_err());
}

// ── replace_posting_account ───────────────────────────────────────────────

#[test]
fn replace_account_changes_uncategorized() {
    let result =
        replace_posting_account(JOURNAL, uuid1(), "expenses:uncategorized", "expenses:food:groceries")
            .unwrap();
    assert!(result.contains("expenses:food:groceries"));
    assert!(!result.contains("expenses:uncategorized"));
}

#[test]
fn replace_account_preserves_amount() {
    let result =
        replace_posting_account(JOURNAL, uuid1(), "expenses:uncategorized", "expenses:food:groceries")
            .unwrap();
    assert!(result.contains("$125.50"));
    // Verify the output line uses exact 44-character account field alignment
    // "expenses:food:groceries" is 23 chars → 21 trailing spaces → total field = 44
    assert!(
        result.contains("    expenses:food:groceries                      $125.50"),
        "posting line must use {{:<44}} alignment; got:\n{}",
        result
    );
}

#[test]
fn replace_account_does_not_touch_other_transaction() {
    let result =
        replace_posting_account(JOURNAL, uuid1(), "expenses:uncategorized", "expenses:food:groceries")
            .unwrap();
    // uuid2's income:salary must be unchanged
    assert!(result.contains("income:salary"));
}

#[test]
fn replace_account_unknown_uuid_returns_err() {
    let bad: Uuid = "ffffffff-ffff-4fff-bfff-ffffffffffff".parse().unwrap();
    assert!(replace_posting_account(JOURNAL, bad, "expenses:uncategorized", "expenses:food").is_err());
}

#[test]
fn replace_account_unknown_old_account_returns_err() {
    assert!(replace_posting_account(
        JOURNAL,
        uuid1(),
        "expenses:does-not-exist",
        "expenses:food"
    )
    .is_err());
}

// ── append_posting_tags ───────────────────────────────────────────────────

#[test]
fn append_tags_to_untagged_postings_adds_inline_comment() {
    // Both postings in uuid1 have no inline `; ...` comment yet.
    let result = append_posting_tags(JOURNAL, uuid1(), &["trip:sample-2026".to_string()]).unwrap();
    // Both posting lines must have the tag appended
    assert!(
        result.contains("expenses:uncategorized")
            && result.contains("; trip:sample-2026"),
        "expected trip:sample-2026 to appear in rewritten journal:\n{}",
        result
    );
    // Both postings of tx1 should have the tag (once each — not on tx2's postings)
    let trip_count = result.matches("trip:sample-2026").count();
    assert_eq!(
        trip_count, 2,
        "tag must be appended to BOTH postings of the transaction; got {trip_count}"
    );
}

#[test]
fn append_tags_does_not_touch_other_transaction() {
    let result = append_posting_tags(JOURNAL, uuid1(), &["trip:sample-2026".to_string()]).unwrap();
    // uuid2's postings must not contain the new tag
    let lines: Vec<&str> = result.lines().collect();
    let id2_idx = lines.iter().position(|l| l.contains("000000000002")).unwrap();
    let tx2_lines: Vec<&str> = lines[id2_idx..].to_vec();
    assert!(
        !tx2_lines.iter().any(|l| l.contains("trip:sample-2026")),
        "tags must not leak into the other transaction block"
    );
}

#[test]
fn append_tags_merges_with_existing_inline_tags() {
    // Posting already has tags; new tags should join into a single comma-separated list.
    let journal = "\
2026-03-05 ! Grocermart Wholesale
    ; glean-id: 00000000-0000-4000-a000-000000000001
    expenses:uncategorized                       $125.50  ; kid:robin
    liabilities:credit:chase-sapphire            -$125.50
";
    let id1: Uuid = "00000000-0000-4000-a000-000000000001".parse().unwrap();
    let result = append_posting_tags(journal, id1, &["trip:sample-2026".to_string()]).unwrap();
    assert!(result.contains("kid:robin"));
    assert!(result.contains("trip:sample-2026"));
    // Must be merged on same line, not duplicated comments
    let first_posting_line = result
        .lines()
        .find(|l| l.contains("expenses:uncategorized"))
        .unwrap();
    assert!(
        first_posting_line.contains("kid:robin") && first_posting_line.contains("trip:sample-2026"),
        "existing tag kid:robin must remain and new tag trip:sample-2026 must be on the same line; got:\n{first_posting_line}"
    );
}

#[test]
fn append_tags_is_idempotent_when_tag_already_present() {
    let journal = "\
2026-03-05 ! Grocermart Wholesale
    ; glean-id: 00000000-0000-4000-a000-000000000001
    expenses:uncategorized                       $125.50  ; kid:robin
    liabilities:credit:chase-sapphire            -$125.50  ; kid:robin
";
    let id1: Uuid = "00000000-0000-4000-a000-000000000001".parse().unwrap();
    let result = append_posting_tags(journal, id1, &["kid:robin".to_string()]).unwrap();
    // Tag appears exactly once per posting still
    let occurrences = result.matches("kid:robin").count();
    assert_eq!(
        occurrences, 2,
        "idempotent: tag already present stays exactly once per posting; got {occurrences}"
    );
}

#[test]
fn append_tags_unknown_uuid_returns_err() {
    let bad: Uuid = "ffffffff-ffff-4fff-bfff-ffffffffffff".parse().unwrap();
    assert!(append_posting_tags(JOURNAL, bad, &["any:tag".to_string()]).is_err());
}

#[test]
fn append_tags_empty_list_is_noop() {
    let result = append_posting_tags(JOURNAL, uuid1(), &[]).unwrap();
    assert_eq!(result, JOURNAL, "empty tag list must leave journal unchanged");
}

// ── Hardening regression tests ─────────────────────────────────────────────

/// A UUID that happens to appear inside a payee or free comment must not be
/// mistaken for the transaction's anchor. find_id_line trims and matches
/// exactly equal to "; glean-id: <uuid>", so a substring hit on any other
/// line cannot route the rewriter to the wrong transaction.
#[test]
fn uuid_embedded_in_payee_text_does_not_anchor_find_id_line() {
    // Note: the payee for the FIRST transaction literally contains the
    // glean-id of the SECOND transaction as a substring. If the rewriter
    // matched on `contains`, set_transaction_flag(JOURNAL, uuid2(), '*')
    // would walk back from THIS payee line and flip the first transaction
    // by mistake.
    let needle = "00000000-0000-4000-a000-000000000002".to_string();
    let journal = format!("\
2026-03-05 ! Grocermart — order id {needle} reference
    ; glean-id: 00000000-0000-4000-a000-000000000001
    expenses:uncategorized                       $125.50
    liabilities:credit:chase-sapphire            -$125.50

2026-03-10 ! Acme Payroll
    ; glean-id: 00000000-0000-4000-a000-000000000002
    assets:checking:chase                        $5000.00
    income:salary                                -$5000.00
");
    let result = set_transaction_flag(&journal, uuid2(), true).unwrap();
    // The FIRST transaction must still be '!', the SECOND must be '*'.
    assert!(result.contains("2026-03-05 ! Grocermart"),
            "first transaction (matching only by substring) must NOT have been flipped");
    assert!(result.contains("2026-03-10 * Acme Payroll"),
            "second transaction (real glean-id match) must have flipped to *");
}

/// find_header_line walks backward past blank lines AND comment lines to
/// find the real transaction header — not just `id_idx - 1`. So inserting
/// free comments between the header and the `; glean-id:` line must not
/// break set_transaction_flag.
#[test]
fn find_header_line_walks_back_past_multiple_comments() {
    let journal = "\
2026-03-05 ! Grocermart
    ; freeform note about this transaction
    ; another comment
    ; glean-id: 00000000-0000-4000-a000-000000000001
    expenses:uncategorized                       $125.50
    liabilities:credit:chase-sapphire            -$125.50
";
    let result = set_transaction_flag(journal, uuid1(), true).unwrap();
    assert!(result.contains("2026-03-05 * Grocermart"),
            "header must flip to * even with two interleaved comments between it and glean-id");
    // And the comment lines must be preserved verbatim.
    assert!(result.contains("; freeform note about this transaction"));
    assert!(result.contains("; another comment"));
}

/// replace_posting_account splits on `;` before reading the amount, so an
/// inline tag comment like `; kid:robin` is preserved byte-for-byte through
/// the recategorization. Old behavior was to grab the last whitespace-
/// separated token as the amount, which would consume tag text instead.
#[test]
fn replace_posting_account_preserves_inline_tag_comment() {
    let journal = "\
2026-03-05 * Grocermart
    ; glean-id: 00000000-0000-4000-a000-000000000001
    expenses:uncategorized                       $125.50  ; kid:robin, impulse
    liabilities:credit:chase-sapphire            -$125.50
";
    let result = replace_posting_account(
        journal,
        uuid1(),
        "expenses:uncategorized",
        "expenses:food:groceries",
    ).unwrap();
    assert!(result.contains("expenses:food:groceries"),
            "account must be replaced");
    assert!(result.contains("; kid:robin, impulse"),
            "inline tag comment must survive recategorization byte-for-byte");
    assert!(result.contains("$125.50"),
            "amount must be preserved (not eaten by the tag-comment parsing)");
}
