use glean_core::error::GleanError;
use glean_core::journal_rewriter::{
    append_posting_tags, remove_posting_tags, replace_posting_account, set_transaction_comment, set_transaction_flag,
};
use uuid::Uuid;

// Two-transaction journal: first is unreviewed (!), second is reviewed (*)
// Posting lines use 44-character account field alignment: `    {account:<44} {amount}`
const JOURNAL: &str = "\
2026-03-05 ! Grocermart Wholesale
    ; glean-id: 10000000-0000-4000-8000-000000000001
    ; glean-import-source: chase-sapphire-csv
    expenses:uncategorized                       $125.50
    liabilities:credit:chase-sapphire            -$125.50

2026-03-10 * Acme Payroll
    ; glean-id: 10000000-0000-4000-8000-000000000002
    assets:checking:chase                        $5000.00
    income:salary                                -$5000.00
";

fn uuid1() -> Uuid {
    "10000000-0000-4000-8000-000000000001".parse().unwrap()
}
fn uuid2() -> Uuid {
    "10000000-0000-4000-8000-000000000002".parse().unwrap()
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
    ; glean-id: 10000000-0000-4000-8000-000000000001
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
    ; glean-id: 10000000-0000-4000-8000-000000000002
    assets:checking:chase                        $5000.00
    income:salary                                -$5000.00";  // No trailing newline
    let uuid2: Uuid = "10000000-0000-4000-8000-000000000002".parse().unwrap();
    let result = set_transaction_comment(journal, uuid2, "glean-note", "hello").unwrap();
    assert!(result.contains("    ; glean-note: hello"));
}

// ── set_transaction_flag ──────────────────────────────────────────────────

#[test]
fn set_flag_pending_becomes_reviewed() {
    let result = set_transaction_flag(JOURNAL, uuid1(), true, "2026/01.journal").unwrap();
    assert!(result.contains("2026-03-05 * Grocermart Wholesale"));
    assert!(!result.contains("2026-03-05 ! Grocermart Wholesale"));
}

#[test]
fn set_flag_does_not_touch_other_transaction() {
    let result = set_transaction_flag(JOURNAL, uuid1(), true, "2026/01.journal").unwrap();
    // uuid2 was already reviewed; ensure its line is unchanged
    assert!(result.contains("2026-03-10 * Acme Payroll"));
}

#[test]
fn set_flag_unknown_uuid_returns_err() {
    let bad: Uuid = "ffffffff-ffff-4fff-bfff-ffffffffffff".parse().unwrap();
    assert!(set_transaction_flag(JOURNAL, bad, true, "2026/01.journal").is_err());
}

#[test]
fn set_flag_star_to_pending() {
    // uuid2 is the reviewed (*) transaction — verify that reviewed: false changes * to !
    let result = set_transaction_flag(JOURNAL, uuid2(), false, "2026/01.journal").unwrap();
    assert!(result.contains("2026-03-10 ! Acme Payroll"));
    assert!(!result.contains("2026-03-10 * Acme Payroll"));
}

#[test]
fn set_flag_already_reviewed_is_idempotent() {
    // uuid2 is already reviewed (*). Setting reviewed=true again must be a no-op
    // success, not an error — this is what lets an already-reviewed transaction be
    // split (the splitter re-asserts the reviewed flag). Review is not one-way.
    let result = set_transaction_flag(JOURNAL, uuid2(), true, "2026/01.journal").unwrap();
    assert!(result.contains("2026-03-10 * Acme Payroll"));
    assert!(!result.contains("2026-03-10 ! Acme Payroll"));
}

#[test]
fn set_flag_already_pending_is_idempotent() {
    // uuid1 is already pending (!). Setting reviewed=false again is a no-op success.
    let result = set_transaction_flag(JOURNAL, uuid1(), false, "2026/01.journal").unwrap();
    assert!(result.contains("2026-03-05 ! Grocermart Wholesale"));
    assert!(!result.contains("2026-03-05 * Grocermart Wholesale"));
}

#[test]
fn set_flag_returns_err_when_header_has_no_flag() {
    // Header with no status token after the date — must be an error, not a guess
    let journal = "\
2026-03-05 Grocermart Wholesale
    ; glean-id: 10000000-0000-4000-8000-000000000001
    expenses:uncategorized                       $125.50
    liabilities:credit:chase-sapphire            -$125.50
";
    assert!(set_transaction_flag(journal, uuid1(), true, "2026/01.journal").is_err());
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
    ; glean-id: 10000000-0000-4000-8000-000000000001
    expenses:uncategorized                       $125.50  ; kid:robin
    liabilities:credit:chase-sapphire            -$125.50
";
    let id1: Uuid = "10000000-0000-4000-8000-000000000001".parse().unwrap();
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
    ; glean-id: 10000000-0000-4000-8000-000000000001
    expenses:uncategorized                       $125.50  ; kid:robin
    liabilities:credit:chase-sapphire            -$125.50  ; kid:robin
";
    let id1: Uuid = "10000000-0000-4000-8000-000000000001".parse().unwrap();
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
    let needle = "10000000-0000-4000-8000-000000000002".to_string();
    let journal = format!("\
2026-03-05 ! Grocermart — order id {needle} reference
    ; glean-id: 10000000-0000-4000-8000-000000000001
    expenses:uncategorized                       $125.50
    liabilities:credit:chase-sapphire            -$125.50

2026-03-10 ! Acme Payroll
    ; glean-id: 10000000-0000-4000-8000-000000000002
    assets:checking:chase                        $5000.00
    income:salary                                -$5000.00
");
    let result = set_transaction_flag(&journal, uuid2(), true, "2026/01.journal").unwrap();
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
    ; glean-id: 10000000-0000-4000-8000-000000000001
    expenses:uncategorized                       $125.50
    liabilities:credit:chase-sapphire            -$125.50
";
    let result = set_transaction_flag(journal, uuid1(), true, "2026/01.journal").unwrap();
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
    ; glean-id: 10000000-0000-4000-8000-000000000001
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

// ── A-JR-1: an elided posting must survive recategorization ────────────────

/// An amount-less ("elided") posting is hledger-legal and VISION #4 blesses it
/// explicitly. The re-render used to take "the text after the last space of the
/// code part" as the amount — for an elided posting that is the ACCOUNT NAME, so
/// `glean categorize` emitted
/// `    expenses:food                                expenses:uncategorized`,
/// a line neither glean nor hledger can parse. Report id `A:A-JR-1`.
#[test]
fn a_jr_1_recategorizing_an_elided_posting_keeps_it_elided() {
    let journal = "\
2026-01-05 ! Grocery Store
    ; glean-id: 10000000-0000-4000-8000-000000000001
    assets:checking                                -$50.00
    expenses:uncategorized
";
    let result =
        replace_posting_account(journal, uuid1(), "expenses:uncategorized", "expenses:food")
            .unwrap();
    assert!(
        !result.contains("expenses:uncategorized"),
        "the old account must be gone, not re-emitted as the amount:\n{result}"
    );
    let posting = result
        .lines()
        .find(|l| l.contains("expenses:food"))
        .expect("rewritten posting");
    assert_eq!(
        posting.trim_end(),
        "    expenses:food",
        "an elided posting must stay elided; got {posting:?}"
    );
}

/// Glean produces elided-and-tagged postings itself (`append_posting_tags`
/// appends `  ; tags` to an amount-less line), so the elided arm must carry the
/// inline comment through rather than dropping it. Report id `A:A-JR-1`.
#[test]
fn a_jr_1_elided_posting_keeps_its_inline_tag_comment() {
    let journal = "\
2026-01-05 ! Grocery Store
    ; glean-id: 10000000-0000-4000-8000-000000000001
    assets:checking                                -$50.00
    expenses:uncategorized  ; kid:emma
";
    let result =
        replace_posting_account(journal, uuid1(), "expenses:uncategorized", "expenses:food")
            .unwrap();
    let posting = result
        .lines()
        .find(|l| l.contains("expenses:food"))
        .expect("rewritten posting");
    assert_eq!(
        posting.trim_end(),
        "    expenses:food  ; kid:emma",
        "an elided posting keeps its inline comment and gains no phantom amount; got {posting:?}"
    );
}

// ── A-JR-2: the rewriter's posting rule must match the parser's ────────────

// Two tabs before the amount: hledger ends an account at two or more
// whitespace characters, and reads a single tab as part of the name.
const TAB_JOURNAL: &str = "2026-01-05 ! Tabbed
\t; glean-id: 10000000-0000-4000-8000-000000000001
\tassets:checking\t\t-$50.00
\texpenses:uncategorized\t\t$50.00
";

const TWO_SPACE_JOURNAL: &str = "2026-01-05 ! Two Space
  ; glean-id: 10000000-0000-4000-8000-000000000001
  assets:checking  -$50.00
  expenses:uncategorized  $50.00
";

/// `parser/journal.rs` accepts any leading space or tab, so a tab-indented
/// posting is listable. `replace_posting_account` required exactly four spaces,
/// so the same posting was not editable — and its tab-separated amount was
/// invisible to the `rsplit_once(' ')` extraction. Both indentations must now
/// re-render to the same house-style line. Report id `A:A-JR-2`.
#[test]
fn a_jr_2_tab_indented_posting_is_rewritten_like_a_space_indented_one() {
    let spaced = "\
2026-01-05 ! Tabbed
    ; glean-id: 10000000-0000-4000-8000-000000000001
    assets:checking                                -$50.00
    expenses:uncategorized                          $50.00
";
    let from_tab =
        replace_posting_account(TAB_JOURNAL, uuid1(), "expenses:uncategorized", "expenses:food")
            .unwrap();
    let from_space =
        replace_posting_account(spaced, uuid1(), "expenses:uncategorized", "expenses:food")
            .unwrap();
    let tab_line = from_tab.lines().find(|l| l.contains("expenses:food")).unwrap();
    let space_line = from_space.lines().find(|l| l.contains("expenses:food")).unwrap();
    assert_eq!(
        tab_line, space_line,
        "a tab-indented posting must re-render exactly like a space-indented one"
    );
    assert!(
        tab_line.contains("$50.00"),
        "the amount of a tab-separated posting must survive the re-render; got {tab_line:?}"
    );
}

/// A two-space posting is hledger-legal (one space is enough) and glean itself
/// lists it, but the rewriter could not find it at all: `glean categorize`
/// failed with "Account 'expenses:uncategorized' not found". Report id `A:A-JR-2`.
#[test]
fn a_jr_2_posting_without_44_column_padding_survives_the_re_render() {
    let result = replace_posting_account(
        TWO_SPACE_JOURNAL,
        uuid1(),
        "expenses:uncategorized",
        "expenses:food",
    )
    .unwrap();
    assert!(
        result.contains("expenses:food") && !result.contains("expenses:uncategorized"),
        "the two-space posting must be found and rewritten:\n{result}"
    );
    assert!(
        result.contains("$50.00"),
        "the amount must survive the re-render:\n{result}"
    );
    assert!(
        result.contains("\n  assets:checking  -$50.00\n"),
        "the untouched posting keeps its own two-space form byte-for-byte:\n{result}"
    );
}

/// The other half of the disagreement: `is_posting_line` also required four
/// spaces, so `add_tags` on a two-space transaction returned `Ok(())` having
/// written nothing at all. Report id `A:A-JR-2`.
#[test]
fn a_jr_2_append_tags_reaches_a_two_space_indented_posting() {
    let result = append_posting_tags(TWO_SPACE_JOURNAL, uuid1(), &["kid:emma".to_string()]).unwrap();
    assert_eq!(
        result.matches("kid:emma").count(),
        2,
        "both two-space postings must be tagged, not silently skipped:\n{result}"
    );
}

// ── A-JR-3: the flag lives in the token after the date ─────────────────────

const BANG_IN_PAYEE: &str = "\
2026-01-05 Hey ! You Cafe
    ; glean-id: 10000000-0000-4000-8000-000000000001
    assets:checking                                -$50.00
    expenses:uncategorized                          $50.00
";

/// hledger's header grammar is `DATE [STATUS] [(CODE)] [PAYEE]`, so the status
/// mark is the token immediately after the date and nothing else. Flipping the
/// first ` ! ` anywhere in the line rewrote the payee of a flagless header and
/// reported success. Report id `A:A-JR-3`.
#[test]
fn a_jr_3_flag_flip_is_anchored_to_the_token_after_the_date() {
    let err = set_transaction_flag(BANG_IN_PAYEE, uuid1(), true, "2026/01.journal").unwrap_err();
    match err {
        GleanError::ParseError { file, line, message } => {
            assert!(
                message.contains("neither"),
                "a flagless header is the neither-flag case whatever its payee says; got {message}"
            );
            // The error used to name the literal string "journal" and a 0-based
            // line number, so it pointed at nothing the user could open.
            assert_eq!(file, "2026/01.journal", "the error names the real path");
            assert_eq!(line, 1, "the header is line 1, counted the way the parser counts");
        }
        other => panic!("want ParseError, got {other:?}"),
    }
}

/// The same payee, this time on a header that really is pending: only the flag
/// token may move, and the ` ! ` inside the payee must survive.
#[test]
fn a_jr_3_flag_flip_leaves_a_bang_inside_the_payee_alone() {
    let journal = "\
2026-01-05 ! Hey ! You Cafe
    ; glean-id: 10000000-0000-4000-8000-000000000001
    assets:checking                                -$50.00
    expenses:uncategorized                          $50.00
";
    let result = set_transaction_flag(journal, uuid1(), true, "2026/01.journal").unwrap();
    assert!(
        result.contains("2026-01-05 * Hey ! You Cafe"),
        "only the status token flips; the payee is untouched:\n{result}"
    );
}

/// A header carrying a flag and no payee at all — `2026-01-05 !` — parses:
/// `TransactionBuilder::from_header` matches `"!"` as the whitespace-delimited
/// token after the date and takes an empty payee, so such a transaction reaches
/// the cache and is reviewable. The old flip searched for `" ! "` and needed a
/// space on BOTH sides, so it rejected this header as flagless; anchoring to the
/// token after the date accepts it. Pins that change so the Go mirror
/// reproduces it.
/// Report id `A:A-JR-3`.
#[test]
fn a_jr_3_flag_flip_handles_a_header_with_a_flag_and_no_payee() {
    let journal = "\
2026-01-05 !
    ; glean-id: 10000000-0000-4000-8000-000000000001
    assets:checking                                -$50.00
    expenses:uncategorized                          $50.00
";
    let result = set_transaction_flag(journal, uuid1(), true, "2026/01.journal").unwrap();
    assert!(
        result.starts_with("2026-01-05 *\n"),
        "the flag flips even with no payee after it:\n{result}"
    );
}

// ── t·F4: the flag flip keeps the `; glean-reviewed:` comment honest ────────

/// A journal can state the review state twice — the header flag and glean's
/// own `; glean-reviewed:` comment. `set_transaction_flag` used to move only
/// the first, so `mark_reviewed` left a transaction reading `*` beside
/// `; glean-reviewed: false`. The parser now settles that disagreement in the
/// header's favour (report `t·F4`), but a comment that contradicts the line it
/// sits under is a lie to the human reading the file and to hledger tooling
/// keyed on the tag. Whichever leg the flip touches, both end up saying the
/// same thing.
///
/// The comment is only ever *updated*, never introduced: a journal that never
/// carried the tag does not acquire one, because glean's own writers don't
/// emit it and inventing metadata is a byte change nobody asked for.
#[test]
fn set_flag_updates_reviewed_comment() {
    let journal = "\
2026-03-05 ! Grocermart Wholesale
    ; glean-id: 10000000-0000-4000-8000-000000000001
    ; glean-reviewed: false
    ; glean-reviewed-by: dad
    expenses:uncategorized                       $125.50
    liabilities:credit:chase-sapphire            -$125.50

2026-03-10 * Acme Payroll
    ; glean-id: 10000000-0000-4000-8000-000000000002
    ; glean-reviewed: true
    assets:checking:chase                        $5000.00
    income:salary                                -$5000.00
";
    let expected = "\
2026-03-05 * Grocermart Wholesale
    ; glean-id: 10000000-0000-4000-8000-000000000001
    ; glean-reviewed: true
    ; glean-reviewed-by: dad
    expenses:uncategorized                       $125.50
    liabilities:credit:chase-sapphire            -$125.50

2026-03-10 * Acme Payroll
    ; glean-id: 10000000-0000-4000-8000-000000000002
    ; glean-reviewed: true
    assets:checking:chase                        $5000.00
    income:salary                                -$5000.00
";
    let result = set_transaction_flag(journal, uuid1(), true, "2026/03.journal").unwrap();
    assert_eq!(
        result, expected,
        "the flag and its comment must agree, and every other byte — \
         indentation, `; glean-reviewed-by:`, the untouched second \
         transaction — must be exactly as it was"
    );
}

/// The mirror case: setting the flag back to pending walks the comment back too.
#[test]
fn set_flag_star_to_pending_updates_reviewed_comment() {
    let journal = "\
2026-03-10 * Acme Payroll
    ; glean-id: 10000000-0000-4000-8000-000000000002
    ; glean-reviewed: true
    assets:checking:chase                        $5000.00
    income:salary                                -$5000.00
";
    let result = set_transaction_flag(journal, uuid2(), false, "2026/03.journal").unwrap();
    assert!(result.contains("2026-03-10 ! Acme Payroll"), "header must flip:\n{result}");
    assert!(result.contains("    ; glean-reviewed: false"), "comment must follow:\n{result}");
    assert!(!result.contains("glean-reviewed: true"), "no stale value left:\n{result}");
}

/// A header already in the requested state, beside a comment that is not: the
/// old idempotent early-return handed the text straight back and the lie
/// survived. It is fixed on the way past.
#[test]
fn set_flag_repairs_a_stale_comment_under_a_correct_header() {
    let journal = "\
2026-03-05 * Grocermart Wholesale
    ; glean-id: 10000000-0000-4000-8000-000000000001
    ; glean-reviewed: false
    expenses:uncategorized                       $125.50
    liabilities:credit:chase-sapphire            -$125.50
";
    let result = set_transaction_flag(journal, uuid1(), true, "2026/03.journal").unwrap();
    assert!(result.contains("2026-03-05 * Grocermart Wholesale"), "header unchanged:\n{result}");
    assert!(result.contains("    ; glean-reviewed: true"), "comment repaired:\n{result}");
}

/// Nothing to do at all — flag and comment already agree — is still a
/// byte-for-byte no-op, so an idempotent call never rewrites a journal.
#[test]
fn set_flag_agreeing_flag_and_comment_is_a_byte_noop() {
    let journal = "\
2026-03-05 * Grocermart Wholesale\r
    ; glean-id: 10000000-0000-4000-8000-000000000001\r
    ; glean-reviewed: true\r
    expenses:uncategorized                       $125.50\r
    liabilities:credit:chase-sapphire            -$125.50\r
";
    let result = set_transaction_flag(journal, uuid1(), true, "2026/03.journal").unwrap();
    assert_eq!(result, journal, "a no-op must not even normalise line endings");
}

#[test]
fn set_flag_adds_no_comment_when_absent() {
    // JOURNAL carries no `; glean-reviewed:` line. Flipping the flag must not
    // invent one — glean's own writers never emit the tag, and a journal the
    // user wrote without it stays without it.
    let result = set_transaction_flag(JOURNAL, uuid1(), true, "2026/03.journal").unwrap();
    assert!(result.contains("2026-03-05 * Grocermart Wholesale"), "header must flip:\n{result}");
    assert!(
        !result.contains("glean-reviewed"),
        "no `; glean-reviewed:` comment may be introduced:\n{result}"
    );
    // Every other byte is the input's.
    assert_eq!(
        result,
        JOURNAL.replacen("2026-03-05 ! Grocermart Wholesale", "2026-03-05 * Grocermart Wholesale", 1),
        "the flag token is the only change"
    );
}

/// A block that states the tag twice is malformed, but glean still must not
/// leave half of it contradicting the header it just wrote.
#[test]
fn set_flag_repairs_every_reviewed_comment_in_the_block() {
    let journal = "\
2026-03-05 ! Grocermart Wholesale
    ; glean-reviewed: false
    ; glean-id: 10000000-0000-4000-8000-000000000001
    ; glean-reviewed: false
    expenses:uncategorized                       $125.50
    liabilities:credit:chase-sapphire            -$125.50
";
    let result = set_transaction_flag(journal, uuid1(), true, "2026/03.journal").unwrap();
    assert_eq!(
        result.matches("glean-reviewed: true").count(),
        2,
        "both copies of the tag must be corrected — including the one \
         *above* the `; glean-id:` line, which nothing requires to come \
         after it:\n{result}"
    );
    assert!(!result.contains("glean-reviewed: false"), "nothing stale left:\n{result}");
}

/// hledger reads a comment as a comma-separated tag list, so
/// `; glean-reviewed: false, kid:emma` carries a second tag glean knows
/// nothing about. Rebuilding the line from a template ate it. Only the
/// boolean token is spliced; the indentation, the spacing after the `:`, the
/// following tag and the trailing whitespace are all user data and survive
/// byte for byte.
#[test]
fn set_flag_preserves_everything_else_on_the_reviewed_comment_line() {
    let journal = "\
2026-03-05 ! Grocermart Wholesale
    ; glean-id: 10000000-0000-4000-8000-000000000001
    ; glean-reviewed:   false, kid:emma   
    expenses:uncategorized                       $125.50
    liabilities:credit:chase-sapphire            -$125.50
";
    let result = set_transaction_flag(journal, uuid1(), true, "2026/03.journal").unwrap();
    assert_eq!(
        result,
        journal
            .replacen("2026-03-05 ! Grocermart Wholesale", "2026-03-05 * Grocermart Wholesale", 1)
            .replacen("false, kid:emma", "true, kid:emma", 1),
        "only the flag token and the boolean token may change; the wide \
         spacing after the `:`, `kid:emma` and the trailing blanks are untouched"
    );
    assert!(result.contains("    ; glean-reviewed:   true, kid:emma   \n"), "{result:?}");
}

/// `parse_glean_comment` requires the prefix `"; glean-"` with exactly one
/// space, so `;  glean-reviewed: false` states nothing glean reads. The
/// rewriter must not read it either — the two must agree about which lines are
/// metadata, which is the whole point of matching the parser's prefix.
#[test]
fn set_flag_leaves_a_comment_the_parser_does_not_recognise_alone() {
    let journal = "\
2026-03-05 ! Grocermart Wholesale
    ; glean-id: 10000000-0000-4000-8000-000000000001
    ;  glean-reviewed: false
    ;glean-reviewed: false
    expenses:uncategorized                       $125.50
    liabilities:credit:chase-sapphire            -$125.50
";
    let result = set_transaction_flag(journal, uuid1(), true, "2026/03.journal").unwrap();
    assert_eq!(
        result,
        journal.replacen("2026-03-05 ! Grocermart Wholesale", "2026-03-05 * Grocermart Wholesale", 1),
        "neither `;  glean-reviewed:` nor `;glean-reviewed:` is glean \
         metadata; only the header flag moves"
    );
}

/// The mirror: a boolean token that already spells what is being written is
/// left alone even though `parse_glean_comment` — which compares the *whole*
/// tag list against `"true"` — reads the line as `false`. Repairing it would
/// write `true` over `true` and rewrite the journal for no change at all.
#[test]
fn set_flag_does_not_rewrite_when_the_boolean_token_already_matches() {
    let journal = "\
2026-03-05 * Grocermart Wholesale
    ; glean-id: 10000000-0000-4000-8000-000000000001
    ; glean-reviewed: true, kid:emma
    expenses:uncategorized                       $125.50
    liabilities:credit:chase-sapphire            -$125.50
";
    let result = set_transaction_flag(journal, uuid1(), true, "2026/03.journal").unwrap();
    assert_eq!(result, journal, "nothing to change means not one byte changes");
}

/// `parse_journal_str` only ever hands *indented* comment lines to
/// `parse_glean_comment` — a line starting at column 0 is skipped as a
/// top-level comment before the indented branch is reached. So a column-0
/// `; glean-reviewed:` states nothing glean reads, and rewriting it would be
/// editing a free comment the user wrote. `reviewed_comments` requires the
/// same indentation the parser does.
#[test]
fn set_flag_leaves_an_unindented_reviewed_comment_alone() {
    let journal = "\
2026-03-05 ! Grocermart Wholesale
; glean-reviewed: false
    ; glean-id: 10000000-0000-4000-8000-000000000001
    expenses:uncategorized                       $125.50
    liabilities:credit:chase-sapphire            -$125.50
";
    let result = set_transaction_flag(journal, uuid1(), true, "2026/03.journal").unwrap();
    assert_eq!(
        result,
        journal.replacen("2026-03-05 ! Grocermart Wholesale", "2026-03-05 * Grocermart Wholesale", 1),
        "a column-0 comment is not glean metadata; only the header flag moves"
    );
}

// ── void / unvoid ──────────────────────────────────────────────────────────

use chrono::NaiveDate;
use glean_core::journal_rewriter::{
    add_void_marker, find_voided, unvoid_transaction, void_transaction, VOID_MARKER,
};
use glean_core::parser::journal::parse_journal_str;

fn d(s: &str) -> NaiveDate { NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap() }

/// The user's hand-voided convention, byte for byte: `; ` before every line,
/// blank separator kept.
const VOIDED_EXPECTED: &str = "\
; glean-void: 2026-09-07 duplicate
; 2026-03-05 ! Grocermart Wholesale
;     ; glean-id: 10000000-0000-4000-8000-000000000001
;     ; glean-import-source: chase-sapphire-csv
;     expenses:uncategorized                       $125.50
;     liabilities:credit:chase-sapphire            -$125.50

2026-03-10 * Acme Payroll
    ; glean-id: 10000000-0000-4000-8000-000000000002
    assets:checking:chase                        $5000.00
    income:salary                                -$5000.00
";

#[test]
fn void_prefixes_every_block_line_and_writes_marker_above_header() {
    let out = void_transaction(JOURNAL, uuid1(), d("2026-09-07"), "duplicate", "j").unwrap();
    assert_eq!(out, VOIDED_EXPECTED);
}

#[test]
fn void_then_unvoid_round_trips_to_original_bytes() {
    let voided = void_transaction(JOURNAL, uuid1(), d("2026-09-07"), "duplicate", "j").unwrap();
    let back = unvoid_transaction(&voided, uuid1(), "j").unwrap();
    assert_eq!(back, JOURNAL);
}

#[test]
fn void_of_already_voided_id_is_not_found() {
    let voided = void_transaction(JOURNAL, uuid1(), d("2026-09-07"), "duplicate", "j").unwrap();
    let err = void_transaction(&voided, uuid1(), d("2026-09-07"), "x", "j").unwrap_err();
    assert!(matches!(err, GleanError::NotFound(_)), "got {err:?}");
    // And the text is untouched: no double prefix anywhere.
    assert!(!voided.contains("; ; "));
}

#[test]
fn unvoid_of_live_id_is_a_validation_error() {
    let err = unvoid_transaction(JOURNAL, uuid1(), "j").unwrap_err();
    assert!(matches!(err, GleanError::ValidationError(ref m) if m.contains("not voided")), "got {err:?}");
}

#[test]
fn unvoid_of_unknown_id_is_not_found() {
    let bad: Uuid = "ffffffff-ffff-4fff-bfff-ffffffffffff".parse().unwrap();
    let err = unvoid_transaction(JOURNAL, bad, "j").unwrap_err();
    assert!(matches!(err, GleanError::NotFound(_)), "got {err:?}");
}

#[test]
fn add_void_marker_on_a_live_transaction_is_not_found() {
    // uuid1 is live in JOURNAL — never voided — so add_void_marker, which only
    // ever looks for a *commented* glean-id line, must not find it.
    let err = add_void_marker(JOURNAL, uuid1(), d("2026-09-07"), "duplicate", "j").unwrap_err();
    assert!(matches!(err, GleanError::NotFound(_)), "got {err:?}");
}

#[test]
fn find_voided_text_of_a_legacy_block_parses_as_one_transaction() {
    // Important #2: VoidedBlock.text must actually be parseable, not merely
    // look like it — this is what task 4's migration reads back.
    let legacy = find_voided(LEGACY_VOIDED);
    let parsed = parse_journal_str(&legacy[0].text, "j", "j").unwrap();
    assert_eq!(parsed.len(), 1);
    assert_eq!(parsed[0].id, uuid1());
}

#[test]
fn void_transaction_output_parses_as_only_the_surviving_live_transaction() {
    // Invariant 1: once voided, the block counts for nothing to the parser —
    // parsing the whole rewritten journal must see exactly the one live
    // transaction that was never touched.
    let voided = void_transaction(JOURNAL, uuid1(), d("2026-09-07"), "duplicate", "j").unwrap();
    let parsed = parse_journal_str(&voided, "j", "j").unwrap();
    assert_eq!(parsed.len(), 1, "the voided block must not parse as a transaction:\n{voided}");
    assert_eq!(parsed[0].id, uuid2());
}

/// hledger allows back-to-back blocks with no blank line. The void finder must
/// stop at the first non-indented line rather than run on to the next header —
/// `block_end` (first blank line) would overrun into Acme Payroll and comment
/// it out too.
#[test]
fn void_stops_at_next_header_when_blocks_are_unseparated() {
    let unseparated = "\
2026-03-05 ! Grocermart Wholesale
    ; glean-id: 10000000-0000-4000-8000-000000000001
    expenses:uncategorized                       $125.50
    liabilities:credit:chase-sapphire            -$125.50
2026-03-10 * Acme Payroll
    ; glean-id: 10000000-0000-4000-8000-000000000002
    assets:checking:chase                        $5000.00
    income:salary                                -$5000.00
";
    let out = void_transaction(unseparated, uuid1(), d("2026-09-07"), "duplicate", "j").unwrap();
    assert!(out.contains("\n2026-03-10 * Acme Payroll\n"), "next block must stay live:\n{out}");
    assert!(!out.contains("; 2026-03-10"), "next block must not be prefixed:\n{out}");
    // A blank line now separates the commented block from the live header.
    assert!(out.contains("-$125.50\n\n2026-03-10"), "blank separator inserted:\n{out}");

    // unvoid is not a byte-exact inverse here: it restores the block's own
    // bytes but has no way to know the separator it strips away on the void
    // side was never in the original, so the inserted blank line survives.
    let back = unvoid_transaction(&out, uuid1(), "j").unwrap();
    let expected_after_round_trip = "\
2026-03-05 ! Grocermart Wholesale
    ; glean-id: 10000000-0000-4000-8000-000000000001
    expenses:uncategorized                       $125.50
    liabilities:credit:chase-sapphire            -$125.50

2026-03-10 * Acme Payroll
    ; glean-id: 10000000-0000-4000-8000-000000000002
    assets:checking:chase                        $5000.00
    income:salary                                -$5000.00
";
    assert_eq!(
        back, expected_after_round_trip,
        "unvoid restores the block's own bytes; the extra blank line between \
         the two transactions is the one visible trace that they were \
         unseparated before voiding:\n{back}"
    );
}

/// A column-0 line that is not a transaction header — an `account` directive,
/// say — can also sit directly under a voided block with no blank line. The
/// live block is only the header's contiguous run of indented lines, so the
/// directive (and its own indented metadata line) must stay live and
/// unprefixed, with a blank line inserted to keep it visibly apart from the
/// commented block above it.
#[test]
fn void_leaves_an_adjoining_account_directive_alone() {
    let journal = "\
2026-03-05 ! Grocermart Wholesale
    ; glean-id: 10000000-0000-4000-8000-000000000001
    expenses:uncategorized                       $125.50
    liabilities:credit:chase-sapphire            -$125.50
account expenses:groceries
    ; glean-type: expense
";
    let out = void_transaction(journal, uuid1(), d("2026-09-07"), "duplicate", "j").unwrap();
    let expected = "\
; glean-void: 2026-09-07 duplicate
; 2026-03-05 ! Grocermart Wholesale
;     ; glean-id: 10000000-0000-4000-8000-000000000001
;     expenses:uncategorized                       $125.50
;     liabilities:credit:chase-sapphire            -$125.50

account expenses:groceries
    ; glean-type: expense
";
    assert_eq!(
        out, expected,
        "the account directive and its indented line must stay live and \
         unprefixed, separated from the voided block by one blank line:\n{out}"
    );
}

#[test]
fn void_rejects_multiline_reason() {
    let err = void_transaction(JOURNAL, uuid1(), d("2026-09-07"), "two\nlines", "j").unwrap_err();
    assert!(matches!(err, GleanError::ValidationError(_)), "got {err:?}");
}

/// A block the user voided by hand: no marker line.
const LEGACY_VOIDED: &str = "\
; 2026-03-05 ! Grocermart Wholesale
;     ; glean-id: 10000000-0000-4000-8000-000000000001
;     expenses:uncategorized                       $125.50
;     liabilities:credit:chase-sapphire            -$125.50

2026-03-10 * Acme Payroll
    ; glean-id: 10000000-0000-4000-8000-000000000002
    assets:checking:chase                        $5000.00
    income:salary                                -$5000.00
";

#[test]
fn unvoid_restores_a_legacy_block_without_marker() {
    let back = unvoid_transaction(LEGACY_VOIDED, uuid1(), "j").unwrap();
    assert!(back.starts_with("2026-03-05 ! Grocermart Wholesale\n    ; glean-id: 10000000-0000-4000-8000-000000000001\n"));
    assert!(!back.contains(VOID_MARKER));
}

#[test]
fn add_void_marker_marks_a_legacy_block_and_refuses_a_second_marker() {
    let marked = add_void_marker(LEGACY_VOIDED, uuid1(), d("2026-09-07"), "duplicate (migrated)", "j").unwrap();
    assert!(marked.starts_with("; glean-void: 2026-09-07 duplicate (migrated)\n; 2026-03-05 ! Grocermart Wholesale"));
    let err = add_void_marker(&marked, uuid1(), d("2026-09-08"), "again", "j").unwrap_err();
    assert!(matches!(err, GleanError::ValidationError(ref m) if m.contains("already")), "got {err:?}");
}

#[test]
fn find_voided_reports_legacy_and_marked_blocks() {
    let legacy = find_voided(LEGACY_VOIDED);
    assert_eq!(legacy.len(), 1);
    assert_eq!(legacy[0].id, Some(uuid1()));
    assert!(legacy[0].marker.is_none());
    assert!(!legacy[0].marker_present, "a legacy block has no marker line above it");
    assert!(legacy[0].text.starts_with("2026-03-05 ! Grocermart Wholesale\n    ; glean-id:"));

    let marked = void_transaction(JOURNAL, uuid1(), d("2026-09-07"), "duplicate of abc", "j").unwrap();
    let found = find_voided(&marked);
    assert_eq!(found.len(), 1);
    assert!(found[0].marker_present);
    let m = found[0].marker.as_ref().unwrap();
    assert_eq!(m.date, d("2026-09-07"));
    assert_eq!(m.reason, "duplicate of abc");
}

#[test]
fn find_voided_ignores_ordinary_comments_and_live_blocks() {
    let text = "; a free comment line\n\n2026-03-10 * Acme Payroll\n    ; glean-id: 10000000-0000-4000-8000-000000000002\n    assets:checking:chase   $5000.00\n    income:salary   -$5000.00\n";
    assert!(find_voided(text).is_empty());
}

/// A legacy voided block (no marker) immediately followed, with no blank
/// line, by an ordinary hand-written comment that happens to mention an
/// account. Stripped of its `; ` prefix, that comment is not indented — it
/// must not be read as part of the block.
#[test]
fn find_voided_stops_before_a_trailing_hand_comment() {
    let text = "\
; 2026-03-05 ! Grocermart Wholesale
;     ; glean-id: 10000000-0000-4000-8000-000000000001
;     expenses:uncategorized                       $125.50
;     liabilities:credit:chase-sapphire            -$125.50
; account expenses:groceries
";
    let found = find_voided(text);
    assert_eq!(found.len(), 1);
    assert!(!found[0].text.contains("account"), "got:\n{}", found[0].text);
}

/// hledger needs two or more spaces between an account and its amount; with
/// one, it reads the amount as part of the account name and rejects the
/// transaction. Accounts pad to a fixed column, and a name at or past that
/// column used to be followed by a single space — glean parsed it, hledger
/// did not. Per-vehicle sub-accounts make such names common.
#[test]
fn a_long_account_is_still_followed_by_two_spaces() {
    let long = "expenses:transportation:auto:fuel:electricity:hatchback"; // 55 chars
    let out = replace_posting_account(JOURNAL, uuid1(), "expenses:uncategorized", long).unwrap();
    let line = out.lines().find(|l| l.contains(long)).unwrap();
    assert!(line.contains(&format!("{long}  $125.50")), "{line:?}");
}

#[test]
fn a_short_account_keeps_the_existing_amount_column() {
    let out = replace_posting_account(JOURNAL, uuid1(), "expenses:uncategorized", "expenses:food:groceries").unwrap();
    assert!(out.contains("    expenses:food:groceries                      $125.50"), "{out}");
}

// ── remove_posting_tags ───────────────────────────────────────────────────

const TAGGED: &str = "\
2026-01-01 * SBB MOBILE
    ; glean-id: 10000000-0000-4000-8000-000000000001
    expenses:transportation:transit:train        $5.50  ; trip:alps
    liabilities:credit:amex                      -$5.50  ; trip:alps, kid:emma

2026-01-02 * Other
    ; glean-id: 10000000-0000-4000-8000-000000000002
    expenses:food                                $9.00  ; trip:alps
    assets:cash                                  -$9.00
";

#[test]
fn remove_tags_strips_the_comment_back_to_the_posting_when_it_was_the_only_tag() {
    let out = remove_posting_tags(TAGGED, uuid1(), &["trip:alps".to_string()]).unwrap();
    assert!(out.contains("    expenses:transportation:transit:train        $5.50\n"), "{out}");
    assert!(out.contains("    liabilities:credit:amex                      -$5.50  ; kid:emma\n"), "{out}");
    // The other transaction keeps its tag.
    assert!(out.contains("$9.00  ; trip:alps"), "{out}");
}

#[test]
fn remove_then_add_restores_the_journal_byte_for_byte() {
    let tag = ["trip:alps".to_string()];
    let journal = "\
2026-01-01 * SBB MOBILE
    ; glean-id: 10000000-0000-4000-8000-000000000001
    expenses:transportation:transit:train        $5.50  ; trip:alps
    liabilities:credit:amex                      -$5.50  ; trip:alps
";
    let removed = remove_posting_tags(journal, uuid1(), &tag).unwrap();
    assert!(!removed.contains("trip:alps"));
    assert_eq!(append_posting_tags(&removed, uuid1(), &tag).unwrap(), journal);
}

#[test]
fn add_then_remove_restores_an_untagged_journal_byte_for_byte() {
    let tag = ["trip:alps".to_string()];
    let added = append_posting_tags(JOURNAL, uuid1(), &tag).unwrap();
    assert_ne!(added, JOURNAL);
    assert_eq!(remove_posting_tags(&added, uuid1(), &tag).unwrap(), JOURNAL);
}

#[test]
fn remove_an_absent_tag_leaves_the_text_identical() {
    let out = remove_posting_tags(TAGGED, uuid1(), &["kid:other".to_string()]).unwrap();
    assert_eq!(out, TAGGED);
}

#[test]
fn remove_tags_from_an_unknown_id_is_an_error() {
    let missing: Uuid = "00000000-0000-4000-a000-0000000000ff".parse().unwrap();
    assert!(remove_posting_tags(TAGGED, missing, &["trip:alps".to_string()]).is_err());
}
