use glean_core::store::GleanStore;
use std::fs;
use tempfile::tempdir;

fn minimal_toml() -> &'static str {
    r#"
[tithing]
base_accounts = ["income:salary"]
exclude_accounts = []
rate = 0.10

[sync]
journal_dir = "."
cache_path = ":memory:"
"#
}

const PENDING_JOURNAL: &str = "2026-03-05 ! Grocermart Wholesale
    ; glean-id: 11111111-1111-4111-b111-111111111111
    expenses:uncategorized               $125.50
    liabilities:credit:chase-sapphire  -$125.50
";

#[test]
fn unreviewed_returns_pending_transactions() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), minimal_toml()).unwrap();
    fs::write(dir.path().join("march.journal"), PENDING_JOURNAL).unwrap();

    let store = GleanStore::from_dir(dir.path()).unwrap();
    let txs = store.unreviewed_transactions(None, None).unwrap();
    assert_eq!(txs.len(), 1);
    assert_eq!(txs[0].payee, "Grocermart Wholesale");
    assert!(!txs[0].reviewed);
}

#[test]
fn unreviewed_year_filter_excludes_other_years() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), minimal_toml()).unwrap();
    fs::write(dir.path().join("march.journal"), PENDING_JOURNAL).unwrap();

    let store = GleanStore::from_dir(dir.path()).unwrap();
    let txs_2025 = store.unreviewed_transactions(Some(2025), None).unwrap();
    assert_eq!(txs_2025.len(), 0, "year filter must exclude transactions from other years");
    let txs_2026 = store.unreviewed_transactions(Some(2026), None).unwrap();
    assert_eq!(txs_2026.len(), 1);
}

#[test]
fn unreviewed_month_filter_excludes_other_months() {
    let jan_journal = "2026-01-10 ! Grocery Store
    ; glean-id: 22222222-2222-4222-b222-222222222222
    expenses:uncategorized               $45.00
    liabilities:credit:chase-sapphire  -$45.00
";
    let mar_journal = "2026-03-15 ! Coffee Shop
    ; glean-id: 33333333-3333-4333-b333-333333333333
    expenses:uncategorized               $10.00
    liabilities:credit:chase-sapphire  -$10.00
";
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), minimal_toml()).unwrap();
    fs::write(dir.path().join("january.journal"), jan_journal).unwrap();
    fs::write(dir.path().join("march.journal"), mar_journal).unwrap();

    let store = GleanStore::from_dir(dir.path()).unwrap();
    let txs_jan = store.unreviewed_transactions(Some(2026), Some(1)).unwrap();
    assert_eq!(txs_jan.len(), 1, "month filter must return only January transaction");
    assert_eq!(txs_jan[0].payee, "Grocery Store");

    let txs_mar = store.unreviewed_transactions(Some(2026), Some(3)).unwrap();
    assert_eq!(txs_mar.len(), 1, "month filter must return only March transaction");
    assert_eq!(txs_mar[0].payee, "Coffee Shop");
}

#[test]
fn mark_reviewed_updates_journal_file() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), minimal_toml()).unwrap();
    let journal_path = dir.path().join("march.journal");
    fs::write(&journal_path, PENDING_JOURNAL).unwrap();

    let mut store = GleanStore::from_dir(dir.path()).unwrap();
    let tx_id: uuid::Uuid = "11111111-1111-4111-b111-111111111111".parse().unwrap();
    store.mark_reviewed(tx_id).unwrap();

    let content = fs::read_to_string(&journal_path).unwrap();
    assert!(content.contains("2026-03-05 * Grocermart Wholesale"), "flag must be * after review");
    assert!(!content.contains("2026-03-05 ! Grocermart Wholesale"), "! flag must be gone");
}

#[test]
fn mark_reviewed_updates_sqlite_so_unreviewed_returns_empty() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), minimal_toml()).unwrap();
    fs::write(dir.path().join("march.journal"), PENDING_JOURNAL).unwrap();

    let mut store = GleanStore::from_dir(dir.path()).unwrap();
    let tx_id: uuid::Uuid = "11111111-1111-4111-b111-111111111111".parse().unwrap();
    store.mark_reviewed(tx_id).unwrap();

    let remaining = store.unreviewed_transactions(None, None).unwrap();
    assert_eq!(remaining.len(), 0);
}

#[test]
fn recategorize_posting_updates_journal_file() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), minimal_toml()).unwrap();
    let journal_path = dir.path().join("march.journal");
    fs::write(&journal_path, PENDING_JOURNAL).unwrap();

    let mut store = GleanStore::from_dir(dir.path()).unwrap();
    let tx_id: uuid::Uuid = "11111111-1111-4111-b111-111111111111".parse().unwrap();
    store
        .recategorize_posting(tx_id, "expenses:uncategorized", "expenses:food:groceries")
        .unwrap();

    let content = fs::read_to_string(&journal_path).unwrap();
    assert!(content.contains("expenses:food:groceries"));
    assert!(!content.contains("expenses:uncategorized"));
    assert!(content.contains("$125.50"), "amount must be preserved");
}

#[test]
fn recategorize_posting_updates_sqlite() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), minimal_toml()).unwrap();
    fs::write(dir.path().join("march.journal"), PENDING_JOURNAL).unwrap();

    let mut store = GleanStore::from_dir(dir.path()).unwrap();
    let tx_id: uuid::Uuid = "11111111-1111-4111-b111-111111111111".parse().unwrap();
    store
        .recategorize_posting(tx_id, "expenses:uncategorized", "expenses:food:groceries")
        .unwrap();

    let txs = store.unreviewed_transactions(None, None).unwrap();
    assert_eq!(txs.len(), 1);
    let posting = txs[0]
        .postings
        .iter()
        .find(|p| p.account == "expenses:food:groceries");
    assert!(posting.is_some(), "SQLite posting must reflect new account");
}

// ── bulk recategorize (search-results → one category) ───────────────────────

const TWO_PENDING: &str = "2026-03-05 ! Grocermart Wholesale
    ; glean-id: 11111111-1111-4111-b111-111111111111
    expenses:uncategorized               $125.50
    liabilities:credit:chase-sapphire  -$125.50

2026-03-06 ! Grocermart Gas
    ; glean-id: 44444444-4444-4444-b444-444444444444
    expenses:uncategorized               $50.00
    liabilities:credit:chase-sapphire  -$50.00
";

#[test]
fn recategorize_many_moves_all_matching_offsets() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), minimal_toml()).unwrap();
    let journal_path = dir.path().join("march.journal");
    fs::write(&journal_path, TWO_PENDING).unwrap();

    let mut store = GleanStore::from_dir(dir.path()).unwrap();
    let id1: uuid::Uuid = "11111111-1111-4111-b111-111111111111".parse().unwrap();
    let id2: uuid::Uuid = "44444444-4444-4444-b444-444444444444".parse().unwrap();

    let n = store.recategorize_many(&[id1, id2], "expenses:food:groceries").unwrap();
    assert_eq!(n.recategorized, 2, "both offsets recategorized");
    assert_eq!(n.skipped_splits, 0);

    let content = fs::read_to_string(&journal_path).unwrap();
    assert!(!content.contains("expenses:uncategorized"), "both offsets moved off uncategorized");
    assert_eq!(content.matches("expenses:food:groceries").count(), 2);
    assert!(content.contains("$125.50") && content.contains("$50.00"), "amounts preserved");
    // Categorizing also marks reviewed: no pending (!) flags should remain.
    assert!(!content.contains(" ! Grocermart"), "recategorized txns are marked reviewed (✓), not pending (!)");
    assert_eq!(store.unreviewed_transactions(None, None).unwrap().len(), 0);
}

#[test]
fn recategorize_many_skips_already_on_target() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), minimal_toml()).unwrap();
    fs::write(dir.path().join("march.journal"), TWO_PENDING).unwrap();
    let mut store = GleanStore::from_dir(dir.path()).unwrap();
    let id1: uuid::Uuid = "11111111-1111-4111-b111-111111111111".parse().unwrap();
    store.recategorize_posting(id1, "expenses:uncategorized", "expenses:food:groceries").unwrap();
    let n = store.recategorize_many(&[id1], "expenses:food:groceries").unwrap();
    assert_eq!(n.recategorized, 0, "already on target is a no-op");
}

const SPLIT_JOURNAL: &str = "2026-03-07 ! Dimestore Run
    ; glean-id: 55555555-5555-4555-b555-555555555555
    expenses:food:groceries              $30.00
    expenses:household                   $20.00
    liabilities:credit:chase-sapphire  -$50.00
";

#[test]
fn recategorize_many_skips_splits_without_mangling() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), minimal_toml()).unwrap();
    let journal_path = dir.path().join("march.journal");
    fs::write(&journal_path, SPLIT_JOURNAL).unwrap();
    let mut store = GleanStore::from_dir(dir.path()).unwrap();
    let split_id: uuid::Uuid = "55555555-5555-4555-b555-555555555555".parse().unwrap();

    let n = store.recategorize_many(&[split_id], "expenses:shopping").unwrap();
    assert_eq!(n.recategorized, 0, "a split must not be recategorized");
    assert_eq!(n.skipped_splits, 1, "the split is reported as skipped");

    // Both original legs untouched — no half-mangle.
    let content = fs::read_to_string(&journal_path).unwrap();
    assert!(content.contains("expenses:food:groceries"));
    assert!(content.contains("expenses:household"));
    assert!(!content.contains("expenses:shopping"));
}

#[test]
fn matches_query_searches_payee_account_amount() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), minimal_toml()).unwrap();
    fs::write(dir.path().join("march.journal"), PENDING_JOURNAL).unwrap();
    let store = GleanStore::from_dir(dir.path()).unwrap();
    let txs = store.unreviewed_transactions(None, None).unwrap();
    let tx = &txs[0]; // Grocermart Wholesale / expenses:uncategorized / 125.50

    assert!(tx.matches_query("grocermart"),        "payee (case-insensitive)");
    assert!(tx.matches_query("UNCATEGORIZED"), "account");
    assert!(tx.matches_query("125.50"),        "amount");
    assert!(tx.matches_query(""),              "empty matches all");
    assert!(!tx.matches_query("zzz-nope"),     "non-match");
}

#[test]
fn matches_query_searches_the_note_case_insensitively() {
    // A note is where a person writes what a row was ("Ruth's birthday
    // present"); one search box must find it like it finds the payee.
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), minimal_toml()).unwrap();
    fs::write(dir.path().join("march.journal"), PENDING_JOURNAL).unwrap();
    let mut store = GleanStore::from_dir(dir.path()).unwrap();
    let id = store.unreviewed_transactions(None, None).unwrap()[0].id;
    store.set_notes(id, "Gift for ZÜRICH cousins").unwrap();

    let txs = store.unreviewed_transactions(None, None).unwrap();
    let tx = &txs[0];
    assert!(tx.matches_query("gift"),        "note, lower-case query");
    assert!(tx.matches_query("zürich"),      "note, Unicode fold (Ü ~ ü)");
    assert!(tx.matches_query("  COUSINS "),  "note, trimmed upper-case query");
    assert!(!tx.matches_query("zurich"),     "accents still matter, as for the payee");

    // And through the scoped read every surface lists from.
    let scoped = store.transactions_in_scope(&glean_core::scope::Scope::everything()).unwrap();
    assert!(scoped.iter().any(|t| t.matches_query("cousins")), "transactions_in_scope carries notes");
}

// ── A-JR-3: categorize must not corrupt a payee or half-apply ───────────────

/// Payee contains ` ! ` and the header carries no flag at all. The flag flip
/// used to be `replacen(" ! ", " * ", 1)` over the whole header line, so it hit
/// the payee: the transaction came back "categorized" with its payee
/// permanently rewritten and its review state unchanged. Report id `A:A-JR-3`.
const BANG_PAYEE_JOURNAL: &str = "2026-03-05 Hey ! You Cafe
    ; glean-id: 11111111-1111-4111-b111-111111111111
    expenses:uncategorized               $127.43  ; made-up amount
    liabilities:credit:chase-sapphire  -$127.43  ; made-up amount
";

/// No flag and no ` ! ` anywhere: the flip errored — but only after
/// `recategorize_posting` had already written the account change to disk in a
/// separate pass, so the user was told the operation failed while half of it
/// had landed. Report id `A:A-JR-3`.
const FLAGLESS_JOURNAL: &str = "2026-03-05 Plain Payee Cafe
    ; glean-id: 11111111-1111-4111-b111-111111111111
    expenses:uncategorized               $127.43  ; made-up amount
    liabilities:credit:chase-sapphire  -$127.43  ; made-up amount
";

fn store_with(journal: &str) -> (tempfile::TempDir, std::path::PathBuf) {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), minimal_toml()).unwrap();
    let journal_path = dir.path().join("march.journal");
    fs::write(&journal_path, journal).unwrap();
    (dir, journal_path)
}

#[test]
fn a_jr_3_categorize_never_rewrites_a_payee() {
    let (dir, journal_path) = store_with(BANG_PAYEE_JOURNAL);
    let mut store = GleanStore::from_dir(dir.path()).unwrap();
    let tx_id: uuid::Uuid = "11111111-1111-4111-b111-111111111111".parse().unwrap();

    // Flagless header with ` ! ` in payee (`GL-06`): inserts `*` after date and
    // preserves `Hey ! You Cafe` verbatim while recategorizing.
    let summary = store
        .recategorize_many(&[tx_id], "expenses:food:groceries")
        .unwrap();
    assert_eq!(summary.recategorized, 1);
    let after = fs::read_to_string(&journal_path).unwrap();
    assert!(
        after.starts_with("2026-03-05 * Hey ! You Cafe\n"),
        "payee must survive byte-for-byte; got:\n{after}"
    );
    assert!(after.contains("expenses:food:groceries"));
}

#[test]
fn a_jr_3_failed_categorize_leaves_the_journal_untouched() {
    let (dir, journal_path) = store_with(FLAGLESS_JOURNAL);
    let mut store = GleanStore::from_dir(dir.path()).unwrap();
    let tx_id: uuid::Uuid = "11111111-1111-4111-b111-111111111111".parse().unwrap();
    let missing_id: uuid::Uuid = "99999999-9999-4999-8999-999999999999".parse().unwrap();

    // Batch with one valid id and one unknown id must fail atomically with nothing written.
    let err = store
        .recategorize_many(&[tx_id, missing_id], "expenses:food:groceries")
        .unwrap_err();
    assert!(format!("{err}").contains("not found"), "got {err:?}");
    assert_eq!(
        fs::read_to_string(&journal_path).unwrap(),
        FLAGLESS_JOURNAL,
        "a categorize that reports failure must leave the journal byte-identical"
    );
}

#[test]
fn a_jr_3_recategorize_and_review_is_all_or_nothing() {
    let (dir, journal_path) = store_with(FLAGLESS_JOURNAL);
    let mut store = GleanStore::from_dir(dir.path()).unwrap();
    let tx_id: uuid::Uuid = "11111111-1111-4111-b111-111111111111".parse().unwrap();

    // Composed edit with an invalid tag must reject before writing account or flag.
    let err = store
        .apply_transaction_edits(
            &[glean_core::store::TransactionEdit {
                tx_id,
                replace_account: Some((
                    "expenses:uncategorized".into(),
                    "expenses:food:groceries".into(),
                )),
                set_reviewed: Some(true),
                add_tags: vec!["bad tag without colon".into()],
                ..Default::default()
            }],
            None,
        )
        .unwrap_err();
    assert!(format!("{err}").contains("separator"), "got {err:?}");
    assert_eq!(
        fs::read_to_string(&journal_path).unwrap(),
        FLAGLESS_JOURNAL,
        "a composed edit that fails validation must leave the journal byte-identical"
    );
}

// ── A-JR-1 / A-JR-2 at the store level: what `glean categorize` runs ────────
//
// Both Repros are `glean categorize` against a journal on disk, but the tests
// that closed them drive `replace_posting_account` / `append_posting_tags` on
// in-memory strings. These two pin the same defects one layer up, through
// `recategorize_many` — the call `glean categorize` actually makes — on a
// temp-dir journal that is re-opened afterwards to prove it still parses.
// They are regression pins, not red→green: the fixes are already in.

/// A transaction whose postings are two-space indented — hledger's minimum, and
/// what a hand-kept or hledger-written journal looks like. Nothing in these
/// tests targets it, so it must come back byte-for-byte.
const TWO_SPACE_BLOCK: &str = "2026-03-06 * Water Bill
  ; glean-id: 88888888-8888-4888-b888-888888888888
  expenses:utilities:water  $40.00
  liabilities:credit:chase-sapphire  -$40.00
";

/// `A:A-JR-1`, on disk: the category leg elides its amount (hledger's
/// auto-balancing form, which VISION #4 blesses). The rewriter used to re-emit
/// the OLD account name in the amount column — `expenses:food  expenses:uncategorized`
/// — leaving a line neither glean nor hledger can read, so the next load of the
/// data dir failed.
#[test]
fn a_jr_1_categorize_keeps_an_elided_category_leg_elided() {
    let journal = format!(
        "2026-03-05 ! Grocery Store\n\
         \x20   ; glean-id: 77777777-7777-4777-b777-777777777777\n\
         \x20   liabilities:credit:chase-sapphire  -$50.00\n\
         \x20   expenses:uncategorized\n\
         \n\
         {TWO_SPACE_BLOCK}"
    );
    let (dir, journal_path) = store_with(&journal);
    let mut store = GleanStore::from_dir(dir.path()).unwrap();
    let tx_id: uuid::Uuid = "77777777-7777-4777-b777-777777777777".parse().unwrap();

    let n = store.recategorize_many(&[tx_id], "expenses:food:groceries").unwrap();
    assert_eq!(n.recategorized, 1, "the elided leg is a category leg like any other");

    let content = fs::read_to_string(&journal_path).unwrap();
    assert!(
        content.lines().any(|l| l.trim() == "expenses:food:groceries"),
        "the leg must stay elided — account alone, no amount column; got:\n{content}"
    );
    assert!(!content.contains("expenses:uncategorized"), "the old account is gone, not re-emitted");
    assert!(
        content.contains(TWO_SPACE_BLOCK),
        "a transaction this call never touched keeps its two-space indentation byte-for-byte; got:\n{content}"
    );

    // The real damage was that the corrupted line stopped the data dir loading,
    // so re-opening is the assertion that matters most.
    let reopened = GleanStore::from_dir(dir.path()).unwrap();
    let balances = reopened.account_balances().unwrap();
    let groceries = balances.iter().find(|(a, _)| a == "expenses:food:groceries");
    assert_eq!(
        groceries.map(|(_, amt)| amt.to_string()),
        Some("50.00".to_string()),
        "the elided leg still balances the transaction after the rewrite; balances: {balances:?}"
    );
}

/// `A:A-JR-2`, on disk: the target transaction's own postings are two-space
/// indented. The rewriter demanded exactly four spaces, so it could not see a
/// posting the parser had already read and listed — `glean categorize` failed
/// with "Account 'expenses:uncategorized' not found in transaction …" on a
/// transaction plainly showing that account.
///
/// The line that IS rewritten comes back in glean's four-space, 44-column house
/// style. That is normalize-on-touch, the accepted write-path contract
/// (`docs/research/mutation-write-path.md`) and already pinned by
/// `replace_account_preserves_amount`; what must not move is everything else.
#[test]
fn a_jr_2_categorize_reaches_a_two_space_indented_posting() {
    let journal = "2026-03-08 ! Corner Cafe\n\
                   \x20 ; glean-id: 99999999-9999-4999-b999-999999999999\n\
                   \x20 expenses:uncategorized  $10.00\n\
                   \x20 liabilities:credit:chase-sapphire  -$10.00\n";
    let (dir, journal_path) = store_with(journal);
    let mut store = GleanStore::from_dir(dir.path()).unwrap();
    let tx_id: uuid::Uuid = "99999999-9999-4999-b999-999999999999".parse().unwrap();

    let n = store.recategorize_many(&[tx_id], "expenses:food:coffee").unwrap();
    assert_eq!(n.recategorized, 1, "a two-space posting is not invisible to the rewriter");

    let content = fs::read_to_string(&journal_path).unwrap();
    assert!(content.contains("expenses:food:coffee"), "the move landed");
    assert!(!content.contains("expenses:uncategorized"));
    assert!(content.contains("$10.00"), "the amount survived the re-render"); // made-up amount
    for untouched in ["  ; glean-id: 99999999-9999-4999-b999-999999999999",
                      "  liabilities:credit:chase-sapphire  -$10.00"] { // made-up amount
        assert!(
            content.lines().any(|l| l == untouched),
            "lines this call did not touch keep their two spaces: {untouched:?}; got:\n{content}"
        );
    }

    let reopened = GleanStore::from_dir(dir.path()).unwrap();
    let txs = reopened.export_transactions(None, None).unwrap();
    assert_eq!(txs.len(), 1, "the file still parses as one transaction");
    assert!(
        txs[0].postings.iter().any(|p| p.account == "expenses:food:coffee"),
        "and it comes back on the new account; got {:?}", txs[0].postings
    );
}

// ── t·F4: reviewing a transaction has to survive the next load ──────────────

/// The whole point of `mark_reviewed`, end to end, on a journal shaped like
/// journals that state the review state twice, in the header flag and in a
/// `; glean-reviewed:` comment. The test adds that comment to the sample's
/// pending transaction.
///
/// Before the t·F4 fix, marking the pending transaction reviewed
/// flipped the header to `*`, left `; glean-reviewed: false` sitting under it,
/// and the next `GleanStore::from_dir` — which rebuilds the cache from the
/// journals every startup, so this is *every* startup — read the comment last
/// and handed the transaction back as pending. The user reviewed it; glean
/// forgot, silently, for as long as the comment was there.
///
/// Both halves of the fix are asserted: the reload (the parser lets the header
/// win) and the bytes on disk (the rewriter keeps the comment honest).
#[test]
fn t_f4_mark_reviewed_survives_a_reload_of_a_journal_with_a_reviewed_comment() {
    let dir = tempdir().unwrap();
    // The fixture's own glean.toml points `journal_dir` at `tests/sample`,
    // which does not exist inside the tempdir — copy the journal and give it a
    // config rooted where it actually lives, or the store loads nothing and
    // this test passes without testing anything.
    fs::write(dir.path().join("glean.toml"), minimal_toml()).unwrap();
    let journal_path = dir.path().join("simple.journal");
    let sample = fs::read_to_string("tests/sample/simple.journal").unwrap();
    let pending_id = "    ; glean-id: 10000000-0000-4000-8000-000000000002\n";
    assert!(sample.contains(pending_id), "the sample's pending transaction moved");
    fs::write(
        &journal_path,
        sample.replace(pending_id, &format!("{pending_id}    ; glean-reviewed: false\n")),
    )
    .unwrap();

    let tx_id: uuid::Uuid = "10000000-0000-4000-8000-000000000002".parse().unwrap();

    let mut store = GleanStore::from_dir(dir.path()).unwrap();
    assert_eq!(
        store.unreviewed_transactions(None, None).unwrap().len(),
        1,
        "the fixture starts with exactly one pending transaction"
    );
    store.mark_reviewed(tx_id).unwrap();
    drop(store);

    // What the next startup reads.
    let reloaded = GleanStore::from_dir(dir.path()).unwrap();
    let tx = reloaded
        .export_transactions(None, None)
        .unwrap()
        .into_iter()
        .find(|t| t.id == tx_id)
        .expect("the reviewed transaction must still be in the journal");
    assert!(
        tx.reviewed,
        "a transaction marked reviewed must still be reviewed after a reload"
    );
    assert!(
        reloaded.unreviewed_transactions(None, None).unwrap().is_empty(),
        "nothing is pending any more"
    );

    // And the file itself no longer contradicts its own header.
    let text = fs::read_to_string(&journal_path).unwrap();
    assert!(text.contains("2026-03-06 * Corner Grocery"), "header flipped:\n{text}");
    assert!(
        text.contains("    ; glean-reviewed: true"),
        "the comment must have been corrected, not left stale:\n{text}"
    );
    assert!(
        !text.contains("glean-reviewed: false"),
        "no `; glean-reviewed: false` may survive under a `*` header:\n{text}"
    );
}
