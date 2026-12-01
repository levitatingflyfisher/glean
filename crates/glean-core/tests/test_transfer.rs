use glean_core::error::GleanError;
use glean_core::store::GleanStore;
use glean_core::transfer::{keep_rank, DuplicateKind};
use rust_decimal_macros::dec;
use std::fs;
use tempfile::tempdir;
use uuid::Uuid;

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

/// Write a balance-sheet-only journal entry (no income/expense postings).
fn write_bs_journal(dir: &std::path::Path, filename: &str, entries: &str) {
    fs::write(dir.join(filename), entries).unwrap();
}

// ── detect_transfers ────────────────────────────────────────────────────────

/// One movement, written once from each side's statement, a day apart. Under
/// `C:C-08` the two blocks are *identical*, not mirrored — that is what one
/// movement looks like twice under double-entry. What this test pins is the date
/// window and the amount; where the two blocks came from is pinned by the C-08
/// tests below.
#[test]
fn detects_pair_same_amount_adjacent_days() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), minimal_toml()).unwrap();

    write_bs_journal(
        dir.path(),
        "march.journal",
        "2026-03-01 ! CC Payment (checking side)
    ; glean-id: aaaaaaaa-aaaa-4aaa-aaaa-aaaaaaaaaaaa
    liabilities:credit:chase-sapphire  $500.00
    assets:checking:chase             -$500.00

2026-03-02 ! CC Payment (sapphire side)
    ; glean-id: bbbbbbbb-bbbb-4bbb-bbbb-bbbbbbbbbbbb
    liabilities:credit:chase-sapphire  $500.00
    assets:checking:chase             -$500.00
",
    );

    let store = GleanStore::from_dir(dir.path()).unwrap();
    let pairs = store.detect_transfers(2026).unwrap();
    assert_eq!(pairs.len(), 1);
    assert_eq!(pairs[0].amount, rust_decimal_macros::dec!(500.00));
}

#[test]
fn detects_pair_within_one_day() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), minimal_toml()).unwrap();
    write_bs_journal(
        dir.path(),
        "march.journal",
        "2026-03-01 ! Transfer A
    ; glean-id: aaaaaaaa-aaaa-4aaa-aaaa-aaaaaaaaaaaa
    assets:savings:chase    $200.00
    assets:checking:chase  -$200.00

2026-03-02 ! Transfer B
    ; glean-id: bbbbbbbb-bbbb-4bbb-bbbb-bbbbbbbbbbbb
    assets:savings:chase    $200.00
    assets:checking:chase  -$200.00
",
    );
    let store = GleanStore::from_dir(dir.path()).unwrap();
    let pairs = store.detect_transfers(2026).unwrap();
    assert_eq!(pairs.len(), 1);
}

#[test]
fn does_not_pair_transactions_with_income_or_expense_postings() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), minimal_toml()).unwrap();
    write_bs_journal(
        dir.path(),
        "march.journal",
        "2026-03-01 ! Grocermart
    ; glean-id: aaaaaaaa-aaaa-4aaa-aaaa-aaaaaaaaaaaa
    expenses:uncategorized               $125.50
    liabilities:credit:chase-sapphire  -$125.50

2026-03-01 ! Grocermart2
    ; glean-id: bbbbbbbb-bbbb-4bbb-bbbb-bbbbbbbbbbbb
    expenses:uncategorized               $125.50
    liabilities:credit:chase-sapphire  -$125.50
",
    );
    let store = GleanStore::from_dir(dir.path()).unwrap();
    let pairs = store.detect_transfers(2026).unwrap();
    assert_eq!(pairs.len(), 0, "transactions with expenses: must not be transfer candidates");
}

#[test]
fn does_not_pair_amount_mismatch() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), minimal_toml()).unwrap();
    write_bs_journal(
        dir.path(),
        "march.journal",
        "2026-03-01 ! Transfer A
    ; glean-id: aaaaaaaa-aaaa-4aaa-aaaa-aaaaaaaaaaaa
    assets:savings:chase    $200.00
    assets:checking:chase  -$200.00

2026-03-01 ! Transfer B
    ; glean-id: bbbbbbbb-bbbb-4bbb-bbbb-bbbbbbbbbbbb
    assets:savings:chase    $300.00
    assets:checking:chase  -$300.00
",
    );
    let store = GleanStore::from_dir(dir.path()).unwrap();
    let pairs = store.detect_transfers(2026).unwrap();
    assert_eq!(pairs.len(), 0);
}

#[test]
fn does_not_pair_transactions_more_than_one_day_apart() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), minimal_toml()).unwrap();
    write_bs_journal(
        dir.path(),
        "march.journal",
        "2026-03-01 ! Transfer A
    ; glean-id: aaaaaaaa-aaaa-4aaa-aaaa-aaaaaaaaaaaa
    assets:savings:chase    $200.00
    assets:checking:chase  -$200.00

2026-03-05 ! Transfer B
    ; glean-id: bbbbbbbb-bbbb-4bbb-bbbb-bbbbbbbbbbbb
    assets:savings:chase    $200.00
    assets:checking:chase  -$200.00
",
    );
    let store = GleanStore::from_dir(dir.path()).unwrap();
    let pairs = store.detect_transfers(2026).unwrap();
    assert_eq!(pairs.len(), 0);
}

#[test]
fn skips_already_linked_transactions() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), minimal_toml()).unwrap();
    write_bs_journal(
        dir.path(),
        "march.journal",
        "2026-03-01 ! Already linked
    ; glean-id: aaaaaaaa-aaaa-4aaa-aaaa-aaaaaaaaaaaa
    ; glean-transfer-pair: cccccccc-cccc-4ccc-cccc-cccccccccccc
    assets:savings:chase    $500.00
    assets:checking:chase  -$500.00

2026-03-01 ! Also linked
    ; glean-id: bbbbbbbb-bbbb-4bbb-bbbb-bbbbbbbbbbbb
    ; glean-transfer-pair: cccccccc-cccc-4ccc-cccc-cccccccccccc
    assets:savings:chase    $500.00
    assets:checking:chase  -$500.00
",
    );
    let store = GleanStore::from_dir(dir.path()).unwrap();
    let pairs = store.detect_transfers(2026).unwrap();
    assert_eq!(pairs.len(), 0, "already-linked transactions must be excluded");
}

// ── link_transfer ───────────────────────────────────────────────────────────

#[test]
fn link_transfer_writes_pair_comment_to_journal_files() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), minimal_toml()).unwrap();

    let journal_path = dir.path().join("march.journal");
    fs::write(
        &journal_path,
        "2026-03-01 ! CC Payment A
    ; glean-id: aaaaaaaa-aaaa-4aaa-aaaa-aaaaaaaaaaaa
    liabilities:credit:chase-sapphire  $500.00
    assets:checking:chase             -$500.00

2026-03-01 ! CC Payment B
    ; glean-id: bbbbbbbb-bbbb-4bbb-bbbb-bbbbbbbbbbbb
    liabilities:credit:chase-sapphire  $500.00
    assets:checking:chase             -$500.00
",
    )
    .unwrap();

    let mut store = GleanStore::from_dir(dir.path()).unwrap();

    let tx_a: uuid::Uuid = "aaaaaaaa-aaaa-4aaa-aaaa-aaaaaaaaaaaa".parse().unwrap();
    let tx_b: uuid::Uuid = "bbbbbbbb-bbbb-4bbb-bbbb-bbbbbbbbbbbb".parse().unwrap();
    store.link_transfer(tx_a, tx_b).unwrap();

    let content = fs::read_to_string(&journal_path).unwrap();
    let occurrences = content.matches("glean-transfer-pair").count();
    assert_eq!(occurrences, 2, "both transactions must have glean-transfer-pair");
}

#[test]
fn link_transfer_makes_pair_invisible_to_detect_again() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), minimal_toml()).unwrap();
    let journal_path = dir.path().join("march.journal");
    fs::write(
        &journal_path,
        "2026-03-01 ! CC Payment A
    ; glean-id: aaaaaaaa-aaaa-4aaa-aaaa-aaaaaaaaaaaa
    liabilities:credit:chase-sapphire  $500.00
    assets:checking:chase             -$500.00

2026-03-01 ! CC Payment B
    ; glean-id: bbbbbbbb-bbbb-4bbb-bbbb-bbbbbbbbbbbb
    liabilities:credit:chase-sapphire  $500.00
    assets:checking:chase             -$500.00
",
    )
    .unwrap();

    // Sanity: this pair IS detectable before it is linked, so the assertion
    // below is about the link, not about the candidate filter.
    let mut store = GleanStore::from_dir(dir.path()).unwrap();
    assert_eq!(store.detect_transfers(2026).unwrap().len(), 1);
    let tx_a: uuid::Uuid = "aaaaaaaa-aaaa-4aaa-aaaa-aaaaaaaaaaaa".parse().unwrap();
    let tx_b: uuid::Uuid = "bbbbbbbb-bbbb-4bbb-bbbb-bbbbbbbbbbbb".parse().unwrap();
    store.link_transfer(tx_a, tx_b).unwrap();

    // After linking, detect_transfers should return empty (SQLite was also updated)
    let pairs_after = store.detect_transfers(2026).unwrap();
    assert_eq!(pairs_after.len(), 0, "linked transactions must not appear in detect_transfers again");
}

#[test]
fn link_transfer_returns_error_for_unknown_uuid() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), minimal_toml()).unwrap();
    // Empty journal dir — no transactions

    let mut store = GleanStore::from_dir(dir.path()).unwrap();
    let nonexistent: uuid::Uuid = "ffffffff-ffff-4fff-bfff-ffffffffffff".parse().unwrap();
    let other: uuid::Uuid = "eeeeeeee-eeee-4eee-beee-eeeeeeeeeeee".parse().unwrap();

    assert!(
        store.link_transfer(nonexistent, other).is_err(),
        "linking non-existent transactions must return an error"
    );
}

// ── C-11: the candidate filter is an allow-list, not two denied prefixes ────

#[test]
fn c_11_opening_balances_against_equity_are_not_transfer_candidates() {
    // Report C:C-11. The `NOT EXISTS` sub-query only excluded `income:` and
    // `expenses:`, so `equity:opening-balances` counted as "balance-sheet" and
    // two equal opening balances on one day were offered as a transfer. First-run
    // onboarding seeds exactly that shape.
    //
    // The two blocks are deliberately a perfect C-08 pair otherwise — same signed
    // accounts, same day, same amount, different import files — so the allow-list
    // is the only thing that can reject them.
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), minimal_toml()).unwrap();
    write_bs_journal(
        dir.path(),
        "january.journal",
        "2026-01-01 * Opening balance chase
    ; glean-id: cccccccc-cccc-4ccc-cccc-cccccccccccc
    ; glean-import-file: onboarding-a.csv
    assets:checking:chase          $250.00
    equity:opening-balances       -$250.00

2026-01-01 * Opening balance chase (seeded again)
    ; glean-id: dddddddd-dddd-4ddd-dddd-dddddddddddd
    ; glean-import-file: onboarding-b.csv
    assets:checking:chase          $250.00
    equity:opening-balances       -$250.00
",
    );
    let store = GleanStore::from_dir(dir.path()).unwrap();
    let pairs = store.detect_transfers(2026).unwrap();
    assert_eq!(
        pairs.len(),
        0,
        "an equity: posting must disqualify a transfer candidate"
    );
}

#[test]
fn c_11_an_invented_top_level_account_is_not_a_transfer_candidate() {
    // Anything the user invents outside assets:/liabilities: is not a
    // balance-sheet leg either. As above, the two blocks would otherwise pair
    // under C-08, so only the allow-list can reject them.
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), minimal_toml()).unwrap();
    write_bs_journal(
        dir.path(),
        "january.journal",
        "2026-01-01 * Mystery A
    ; glean-id: cccccccc-cccc-4ccc-cccc-ccccccccccc1
    ; glean-import-file: mystery-a.csv
    assets:checking:chase          $250.00
    reimbursable:work             -$250.00

2026-01-01 * Mystery B
    ; glean-id: dddddddd-dddd-4ddd-dddd-ddddddddddd1
    ; glean-import-file: mystery-b.csv
    assets:checking:chase          $250.00
    reimbursable:work             -$250.00
",
    );
    let store = GleanStore::from_dir(dir.path()).unwrap();
    let pairs = store.detect_transfers(2026).unwrap();
    assert_eq!(
        pairs.len(),
        0,
        "a top-level account glean does not know must disqualify a candidate"
    );
}

#[test]
fn c_11_a_bare_assets_or_liabilities_account_is_still_a_candidate() {
    // Guard on the allow-list itself: a bare `assets` / `liabilities` (no colon)
    // is inside the tree, consistent with A:A-DB-4.
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), minimal_toml()).unwrap();
    write_bs_journal(
        dir.path(),
        "january.journal",
        "2026-01-01 * Bare A
    ; glean-id: cccccccc-cccc-4ccc-cccc-ccccccccccc2
    assets                         $250.00
    liabilities                   -$250.00

2026-01-01 * Bare B
    ; glean-id: dddddddd-dddd-4ddd-dddd-ddddddddddd2
    assets                         $250.00
    liabilities                   -$250.00
",
    );
    let store = GleanStore::from_dir(dir.path()).unwrap();
    let pairs = store.detect_transfers(2026).unwrap();
    assert_eq!(
        pairs.len(),
        1,
        "a bare assets/liabilities account is still balance-sheet"
    );
}

// ── C-08: what makes two balance-sheet blocks one movement ─────────────
//
// Revised after `ffd9602`, which required the two legs to be *complementary* —
// the account holding the positive side in `a` holding the negative side in `b`.
// That is the wrong predicate for glean's model. A transfer pair exists for one
// movement that arrived in two statement files (`docs/standing-decisions-2026-08.md`
// §C4); once the user categorises each side's `*:uncategorized` offset to its
// counterparty, the two blocks are byte-identical under double-entry
// (`liabilities:credit:amex +500 / assets:checking -500` from either statement).
// The complementary rule rejected exactly that real pair and accepted two
// *contradictory* blocks instead. The rule is now:
//
//   1. dates within ±1 day,
//   2. the two signed account sets are equal
//      (`a.positive == b.positive && a.negative == b.negative`), and
//   3. the two blocks did not come from the same import file —
//      `glean-import-file`, falling back to `glean-import-source` when there is
//      no file tag; no import metadata at all (hand-written) passes.

#[test]
fn c_08_one_movement_seen_in_two_statements_pairs() {
    // Report C:C-08. The shape the pair exists for: the same $500 card payment
    // recorded from the checking statement and from the Amex statement. Both
    // blocks read identically — that is what double-entry does — and the only
    // thing separating them is which file they were imported from.
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), minimal_toml()).unwrap();
    write_bs_journal(
        dir.path(),
        "january.journal",
        "2026-01-15 * Amex payment
    ; glean-id: aaaaaaaa-1111-4111-a111-111111111111
    ; glean-import-file: chase-checking-2026-01.csv
    liabilities:credit:amex         $500.00
    assets:checking:chase          -$500.00

2026-01-15 * AUTOPAY PAYMENT THANK YOU
    ; glean-id: bbbbbbbb-2222-4222-a222-222222222222
    ; glean-import-file: amex-2026-01.csv
    liabilities:credit:amex         $500.00
    assets:checking:chase          -$500.00
",
    );
    let store = GleanStore::from_dir(dir.path()).unwrap();
    let pairs = store.detect_transfers(2026).unwrap();
    assert_eq!(
        pairs.len(),
        1,
        "one movement seen from two statement files is the transfer pair"
    );
    assert_eq!(pairs[0].amount, rust_decimal_macros::dec!(500.00));
}

#[test]
fn c_08_two_blocks_from_the_same_import_file_are_not_a_pair() {
    // The report's repro: the same $500 Amex payment imported twice from the
    // same statement. Two identical blocks carrying the same
    // `glean-import-file` are a duplicate for `importer/duplicates.rs`, not a
    // transfer — offering them as one launders a double-count into the ledger
    // under a `glean-transfer-pair` tag that reads as reviewed.
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), minimal_toml()).unwrap();
    write_bs_journal(
        dir.path(),
        "january.journal",
        "2026-01-15 * Amex payment
    ; glean-id: aaaaaaaa-1111-4111-a111-111111111113
    ; glean-import-file: amex-2026-01.csv
    liabilities:credit:amex         $500.00
    assets:checking:chase          -$500.00

2026-01-15 * Amex payment
    ; glean-id: bbbbbbbb-2222-4222-a222-222222222224
    ; glean-import-file: amex-2026-01.csv
    liabilities:credit:amex         $500.00
    assets:checking:chase          -$500.00
",
    );
    let store = GleanStore::from_dir(dir.path()).unwrap();
    let pairs = store.detect_transfers(2026).unwrap();
    assert_eq!(
        pairs.len(),
        0,
        "one statement imported twice is a duplicate, not a transfer"
    );
}

#[test]
fn c_08_the_same_import_source_counts_when_there_is_no_file_tag() {
    // `glean-import-file` is the discriminator; `glean-import-source` is the
    // fallback for a block that carries no file tag. Two identical blocks from
    // the same source are still the same statement.
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), minimal_toml()).unwrap();
    write_bs_journal(
        dir.path(),
        "january.journal",
        "2026-01-15 * Amex payment
    ; glean-id: aaaaaaaa-1111-4111-a111-111111111115
    ; glean-import-source: amex-csv
    liabilities:credit:amex         $500.00
    assets:checking:chase          -$500.00

2026-01-15 * Amex payment
    ; glean-id: bbbbbbbb-2222-4222-a222-222222222226
    ; glean-import-source: amex-csv
    liabilities:credit:amex         $500.00
    assets:checking:chase          -$500.00
",
    );
    let store = GleanStore::from_dir(dir.path()).unwrap();
    let pairs = store.detect_transfers(2026).unwrap();
    assert_eq!(
        pairs.len(),
        0,
        "the import source is the fallback discriminator when no file tag exists"
    );
}

#[test]
fn c_08_hand_written_blocks_with_no_import_metadata_still_pair() {
    // Nothing to compare — the journal is the user's file and a hand-written
    // entry carries no import tags. Condition 3 passes and the pair stands.
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), minimal_toml()).unwrap();
    write_bs_journal(
        dir.path(),
        "january.journal",
        "2026-01-15 * Amex payment
    ; glean-id: aaaaaaaa-1111-4111-a111-111111111117
    liabilities:credit:amex         $500.00
    assets:checking:chase          -$500.00

2026-01-15 * Amex payment
    ; glean-id: bbbbbbbb-2222-4222-a222-222222222228
    liabilities:credit:amex         $500.00
    assets:checking:chase          -$500.00
",
    );
    let store = GleanStore::from_dir(dir.path()).unwrap();
    let pairs = store.detect_transfers(2026).unwrap();
    assert_eq!(
        pairs.len(),
        1,
        "with no import metadata there is nothing to disqualify the pair"
    );
}

#[test]
fn c_08_contradictory_legs_are_not_a_pair() {
    // The shape `ffd9602` accepted and this revision rejects: one block says the
    // money went checking → amex, the other says amex → checking. Those are two
    // opposite movements, not one movement seen twice — linking them would net
    // to zero and hide a real pair of transactions.
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), minimal_toml()).unwrap();
    write_bs_journal(
        dir.path(),
        "january.journal",
        "2026-01-15 * Move to card
    ; glean-id: aaaaaaaa-1111-4111-a111-111111111119
    ; glean-import-file: chase-checking-2026-01.csv
    liabilities:credit:amex         $500.00
    assets:checking:chase          -$500.00

2026-01-15 * Move back
    ; glean-id: bbbbbbbb-2222-4222-a222-222222222230
    ; glean-import-file: amex-2026-01.csv
    assets:checking:chase           $500.00
    liabilities:credit:amex        -$500.00
",
    );
    let store = GleanStore::from_dir(dir.path()).unwrap();
    let pairs = store.detect_transfers(2026).unwrap();
    assert_eq!(
        pairs.len(),
        0,
        "contradictory legs are two movements, not one"
    );
}

#[test]
fn c_08_two_different_movements_on_one_day_do_not_chain() {
    // checking → savings and savings → brokerage, same day, same amount. The old
    // complementary test chained them on the shared `assets:savings:chase` leg
    // and reported one transfer where the user made two. Equal signed account
    // sets stops it.
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), minimal_toml()).unwrap();
    write_bs_journal(
        dir.path(),
        "january.journal",
        "2026-01-15 * To savings
    ; glean-id: aaaaaaaa-1111-4111-a111-111111111121
    assets:savings:chase            $500.00
    assets:checking:chase          -$500.00

2026-01-15 * On to the brokerage
    ; glean-id: bbbbbbbb-2222-4222-a222-222222222232
    assets:brokerage:vanguard       $500.00
    assets:savings:chase           -$500.00
",
    );
    let store = GleanStore::from_dir(dir.path()).unwrap();
    let pairs = store.detect_transfers(2026).unwrap();
    assert_eq!(
        pairs.len(),
        0,
        "two distinct movements sharing one account are not a transfer pair"
    );
}


// ── C-09: link_transfer validates before it writes ─────────────────────────

const PAIRED_JOURNAL: &str = "2026-03-01 ! Transfer A
    ; glean-id: aaaaaaaa-aaaa-4aaa-aaaa-aaaaaaaaaaaa
    assets:savings:chase    $500.00
    assets:checking:chase  -$500.00

2026-03-01 ! Transfer B
    ; glean-id: bbbbbbbb-bbbb-4bbb-bbbb-bbbbbbbbbbbb
    assets:savings:chase    $500.00
    assets:checking:chase  -$500.00
";

#[test]
fn c_09_link_transfer_rejects_a_self_link() {
    // Report C:C-09. `link_transfer(a, a)` used to return Ok(()) and leave
    // `; glean-transfer-pair: <uuid>` on a transaction no other transaction
    // shares — a permanent one-legged "transfer" in the journal on disk.
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), minimal_toml()).unwrap();
    let journal_path = dir.path().join("march.journal");
    fs::write(&journal_path, PAIRED_JOURNAL).unwrap();

    let mut store = GleanStore::from_dir(dir.path()).unwrap();
    let tx_a: uuid::Uuid = "aaaaaaaa-aaaa-4aaa-aaaa-aaaaaaaaaaaa".parse().unwrap();

    let err = store.link_transfer(tx_a, tx_a).unwrap_err();
    match &err {
        GleanError::ValidationError(msg) => {
            assert_eq!(msg, "cannot link a transaction to itself");
        }
        other => panic!("expected ValidationError, got {other:?}"),
    }

    let content = fs::read_to_string(&journal_path).unwrap();
    assert!(
        !content.contains("glean-transfer-pair"),
        "a rejected self-link must not write a half-pair to the journal"
    );
}

#[test]
fn c_09_link_transfer_refuses_a_side_that_is_already_paired() {
    // Re-linking used to overwrite the old tag with no warning, orphaning the
    // former partner. Refuse instead — before the first atomic_write.
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), minimal_toml()).unwrap();
    let journal_path = dir.path().join("march.journal");
    fs::write(
        &journal_path,
        "2026-03-01 ! Already linked
    ; glean-id: aaaaaaaa-aaaa-4aaa-aaaa-aaaaaaaaaaaa
    ; glean-transfer-pair: cccccccc-cccc-4ccc-cccc-cccccccccccc
    assets:savings:chase    $500.00
    assets:checking:chase  -$500.00

2026-03-01 ! Unlinked
    ; glean-id: bbbbbbbb-bbbb-4bbb-bbbb-bbbbbbbbbbbb
    assets:savings:chase    $500.00
    assets:checking:chase  -$500.00
",
    )
    .unwrap();

    let mut store = GleanStore::from_dir(dir.path()).unwrap();
    let tx_a: uuid::Uuid = "aaaaaaaa-aaaa-4aaa-aaaa-aaaaaaaaaaaa".parse().unwrap();
    let tx_b: uuid::Uuid = "bbbbbbbb-bbbb-4bbb-bbbb-bbbbbbbbbbbb".parse().unwrap();

    for (first, second) in [(tx_a, tx_b), (tx_b, tx_a)] {
        let err = store.link_transfer(first, second).unwrap_err();
        match &err {
            GleanError::ValidationError(msg) => assert_eq!(
                msg,
                "transaction aaaaaaaa-aaaa-4aaa-aaaa-aaaaaaaaaaaa is already part of \
                 transfer pair cccccccc-cccc-4ccc-cccc-cccccccccccc"
            ),
            other => panic!("expected ValidationError, got {other:?}"),
        }
    }

    let content = fs::read_to_string(&journal_path).unwrap();
    assert_eq!(
        content.matches("glean-transfer-pair").count(),
        1,
        "a refused re-link must leave the journal exactly as it was"
    );
}

// ── detect_duplicates / keep policy ────────────────────────────────────────

fn uid(s: &str) -> Uuid { s.parse().unwrap() }
const A: &str = "aaaaaaaa-aaaa-4aaa-aaaa-aaaaaaaaaaaa";
const B: &str = "bbbbbbbb-bbbb-4bbb-bbbb-bbbbbbbbbbbb";

fn toml_with_precedence(list: &[&str]) -> String {
    let items: Vec<String> = list.iter().map(|s| format!("\"{s}\"")).collect();
    format!("{}\n[import.accounts]\n\"chase-checking\" = \"assets:checking:chase\"\n\"amex\" = \"liabilities:credit:amex\"\n\n[void]\nkeep_precedence = [{}]\n", minimal_toml(), items.join(", "))
}

fn toml_with_window(window_days: u32) -> String {
    format!("{}\n[import.accounts]\n\"chase-checking\" = \"assets:checking:chase\"\n\"amex\" = \"liabilities:credit:amex\"\n\n[void]\nwindow_days = {window_days}\n", minimal_toml())
}

#[test]
fn keep_rank_orders_listed_first_then_assets_then_name() {
    let prec = vec!["assets:checking:fidelity".to_string(), "assets:checking:c1".to_string()];
    assert!(keep_rank("assets:checking:fidelity", &prec) < keep_rank("assets:checking:c1", &prec));
    assert!(keep_rank("assets:checking:c1", &prec) < keep_rank("assets:savings:zzz", &prec));
    assert!(keep_rank("assets:savings:zzz", &prec) < keep_rank("liabilities:credit:amex", &prec));
    assert!(keep_rank("liabilities:credit:a", &prec) < keep_rank("liabilities:credit:b", &prec));
}

/// Card payment seen from both statements, both sides categorized. Spec §4.
#[test]
fn categorized_pair_voids_the_card_side_by_default() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), toml_with_precedence(&[])).unwrap();
    write_bs_journal(dir.path(), "march.journal", &format!("\
2026-03-01 * PAYMENT TO AMEX
    ; glean-id: {A}
    ; glean-import-source: chase-checking-csv
    ; glean-import-file: /s/chase.csv
    liabilities:credit:amex  $500.00
    assets:checking:chase   -$500.00

2026-03-02 ! AUTOPAY PAYMENT - THANK YOU
    ; glean-id: {B}
    ; glean-import-source: amex-csv
    ; glean-import-file: /s/amex.csv
    liabilities:credit:amex  $500.00
    assets:checking:chase   -$500.00
"));
    let store = GleanStore::from_dir(dir.path()).unwrap();
    let pairs = store.detect_duplicates(2026).unwrap();
    assert_eq!(pairs.len(), 1);
    let p = &pairs[0];
    assert_eq!((p.keep, p.void), (uid(A), uid(B)), "asset side kept, card side voided");
    assert_eq!(p.kind, DuplicateKind::Categorized);
    assert_eq!(p.amount, dec!(500.00));
    assert!(p.blocker.is_none());
    assert!(p.survivor_recat.is_none());
    assert_eq!(p.keep_date, chrono::NaiveDate::from_ymd_opt(2026, 3, 1).unwrap());
    assert_eq!(p.void_date, chrono::NaiveDate::from_ymd_opt(2026, 3, 2).unwrap());
    assert_eq!(p.date, p.keep_date.min(p.void_date), "`date` stays the earlier of the two");
}

#[test]
fn precedence_list_overrides_the_default_order() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), toml_with_precedence(&["liabilities:credit:amex", "assets:checking:chase"])).unwrap();
    write_bs_journal(dir.path(), "march.journal", &format!("\
2026-03-01 * PAYMENT TO AMEX
    ; glean-id: {A}
    ; glean-import-source: chase-checking-csv
    liabilities:credit:amex  $500.00
    assets:checking:chase   -$500.00

2026-03-02 ! AUTOPAY PAYMENT - THANK YOU
    ; glean-id: {B}
    ; glean-import-source: amex-csv
    liabilities:credit:amex  $500.00
    assets:checking:chase   -$500.00
"));
    let store = GleanStore::from_dir(dir.path()).unwrap();
    let p = &store.detect_duplicates(2026).unwrap()[0];
    assert_eq!((p.keep, p.void), (uid(B), uid(A)));
}

/// The 12 pending rows today: bank side categorized, card side still
/// `income:uncategorized`. Same signed amount on the shared account.
#[test]
fn one_sided_pair_is_detected_and_voids_the_uncategorized_card_side() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), toml_with_precedence(&[])).unwrap();
    write_bs_journal(dir.path(), "march.journal", &format!("\
2026-03-01 * PAYMENT TO AMEX
    ; glean-id: {A}
    ; glean-import-source: chase-checking-csv
    liabilities:credit:amex  $500.00
    assets:checking:chase   -$500.00

2026-03-02 ! AUTOPAY PAYMENT - THANK YOU
    ; glean-id: {B}
    ; glean-import-source: amex-csv
    liabilities:credit:amex  $500.00
    income:uncategorized    -$500.00
"));
    let store = GleanStore::from_dir(dir.path()).unwrap();
    let pairs = store.detect_duplicates(2026).unwrap();
    assert_eq!(pairs.len(), 1);
    let p = &pairs[0];
    assert_eq!(p.kind, DuplicateKind::OneSided);
    assert_eq!((p.keep, p.void), (uid(A), uid(B)));
    assert!(p.survivor_recat.is_none());
}

/// Inverted preference: the uncategorized side is the one to keep, so the
/// categorized copy is voided AND the survivor's offset is recategorized.
#[test]
fn one_sided_pair_with_inverted_preference_recategorizes_the_survivor() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), toml_with_precedence(&["liabilities:credit:amex"])).unwrap();
    write_bs_journal(dir.path(), "march.journal", &format!("\
2026-03-01 * PAYMENT TO AMEX
    ; glean-id: {A}
    ; glean-import-source: chase-checking-csv
    liabilities:credit:amex  $500.00
    assets:checking:chase   -$500.00

2026-03-02 ! AUTOPAY PAYMENT - THANK YOU
    ; glean-id: {B}
    ; glean-import-source: amex-csv
    liabilities:credit:amex  $500.00
    income:uncategorized    -$500.00
"));
    let mut store = GleanStore::from_dir(dir.path()).unwrap();
    let p = store.detect_duplicates(2026).unwrap().remove(0);
    assert_eq!((p.keep, p.void), (uid(B), uid(A)));
    assert_eq!(p.survivor_recat.as_deref(), Some("assets:checking:chase"));

    store.void_duplicate(&p).unwrap();
    let left = store.export_transactions(Some(2026), None).unwrap();
    assert_eq!(left.len(), 1);
    assert_eq!(left[0].id, uid(B));
    assert!(left[0].postings.iter().any(|x| x.account == "assets:checking:chase" && x.amount == dec!(-500.00)));
    assert!(left[0].postings.iter().all(|x| !x.account.ends_with(":uncategorized")));

    // F4 — the void marker is the audit trail for the *other* half of this
    // write. `glean unvoid` restores the commented-out copy but does not move
    // the survivor's offset back, so the move has to be recorded where the
    // person undoing will see it.
    let text = fs::read_to_string(dir.path().join("march.journal")).unwrap();
    let marker = text
        .lines()
        .find(|l| l.starts_with("; glean-void:"))
        .unwrap_or_else(|| panic!("no void marker in:\n{text}"));
    assert!(marker.contains("survivor offset"), "{marker}");
    assert!(marker.contains("income:uncategorized"), "the offset it moved from: {marker}");
    assert!(marker.contains("assets:checking:chase"), "the offset it moved to: {marker}");
}

#[test]
fn self_cancelling_pair_is_reported_with_a_blocker_not_voided() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), toml_with_precedence(&[])).unwrap();
    write_bs_journal(dir.path(), "march.journal", &format!("\
2026-03-01 * AUTOPAY
    ; glean-id: {A}
    ; glean-import-source: citi-csv
    ; glean-import-file: /s/citi-1.csv
    liabilities:credit:citi  $300.00
    liabilities:credit:citi  -$300.00

2026-03-02 ! AUTOPAY
    ; glean-id: {B}
    ; glean-import-source: citi-csv
    ; glean-import-file: /s/citi-2.csv
    liabilities:credit:citi  $300.00
    liabilities:credit:citi  -$300.00
"));
    let mut store = GleanStore::from_dir(dir.path()).unwrap();
    let pairs = store.detect_duplicates(2026).unwrap();
    assert_eq!(pairs.len(), 1);
    let p = pairs[0].clone();
    assert!(p.blocker.as_deref().unwrap_or("").contains("categoriz"), "got {:?}", p.blocker);
    let err = store.void_duplicate(&p).unwrap_err();
    assert!(matches!(err, GleanError::ValidationError(_)));
}

#[test]
fn two_identical_movements_make_two_pairs() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), toml_with_precedence(&[])).unwrap();
    let mut j = String::new();
    for (n, src, file) in [(1, "chase-checking-csv", "c"), (2, "chase-checking-csv", "c"), (3, "amex-csv", "a"), (4, "amex-csv", "a")] {
        j.push_str(&format!("2026-03-01 ! Pay\n    ; glean-id: 00000000-0000-4000-a000-00000000000{n}\n    ; glean-import-source: {src}\n    ; glean-import-file: /s/{file}.csv\n    liabilities:credit:amex  $5.46\n    assets:checking:chase   -$5.46\n\n")); // made-up amount
    }
    write_bs_journal(dir.path(), "march.journal", &j);
    let store = GleanStore::from_dir(dir.path()).unwrap();
    assert_eq!(store.detect_duplicates(2026).unwrap().len(), 2);
}

/// `fidelity-pdf` is an institution slug in its own right — `FidelityPdf.slug()`
/// *is* its `import_source()` — and it books to a different account than the CSV
/// `fidelity`. Resolving by stripping the `-pdf` suffix first credits these rows
/// to `assets:retirement:fidelity`, which is not where the PDF importer put
/// them; and since the resolved account is what `keep_rank` ranks, a wrong one
/// can flip which side of the pair survives. The same ordering bug would miss an
/// `[import.accounts]` override keyed `"fidelity-pdf"` entirely.
#[test]
fn a_pdf_import_source_resolves_to_its_own_institution_account() {
    let dir = tempdir().unwrap();
    // Deliberately no `[import.accounts]` entry for fidelity-pdf — the built-in
    // default for the PDF variant is what is under test.
    fs::write(dir.path().join("glean.toml"), toml_with_precedence(&[])).unwrap();
    write_bs_journal(dir.path(), "march.journal", &format!("\
2026-03-01 * TRANSFER TO FIDELITY
    ; glean-id: {A}
    ; glean-import-source: chase-checking-csv
    ; glean-import-file: /s/chase.csv
    assets:investments:fidelity  $1000.00
    assets:checking:chase       -$1000.00

2026-03-02 ! ELECTRONIC FUNDS TRANSFER
    ; glean-id: {B}
    ; glean-import-source: fidelity-pdf
    ; glean-import-file: /s/fidelity.pdf
    assets:investments:fidelity  $1000.00
    assets:checking:chase       -$1000.00
"));
    let store = GleanStore::from_dir(dir.path()).unwrap();
    let pairs = store.detect_duplicates(2026).unwrap();
    assert_eq!(pairs.len(), 1);
    let p = &pairs[0];
    assert_eq!((p.keep, p.void), (uid(A), uid(B)));
    assert_eq!(p.keep_account, "assets:checking:chase");
    assert_eq!(
        p.void_account, "assets:investments:fidelity",
        "fidelity-pdf must resolve to the PDF institution's own account, not to \
         the CSV fidelity's assets:retirement:fidelity"
    );
}

/// A genuine, already-linked transfer must never be offered as the `keep` side
/// of a duplicate pair. Pass (a) inherits `transfer_pair IS NULL` from
/// `detect_transfers`' SQL; pass (b) dropped it, so a $60 cash advance carrying
/// `; glean-transfer-pair:` was paired with an unrelated pending $60 Corner Grocery
/// charge on the shared card — and, ranking assets above liabilities, offered
/// to void the Corner Grocery charge with no blocker at all.
#[test]
fn f1_a_linked_transfer_is_not_offered_as_a_duplicate_partner() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), toml_with_precedence(&[])).unwrap();
    write_bs_journal(dir.path(), "march.journal", &format!("\
2026-03-01 * CASH ADVANCE
    ; glean-id: {A}
    ; glean-import-source: chase-checking-csv
    ; glean-import-file: /s/chase.csv
    ; glean-transfer-pair: cccccccc-cccc-4ccc-cccc-cccccccccccc
    assets:checking:chase     $60.00
    liabilities:credit:amex  -$60.00

2026-03-02 ! CORNER GROCERY
    ; glean-id: {B}
    ; glean-import-source: amex-csv
    ; glean-import-file: /s/amex.csv
    expenses:uncategorized    $60.00
    liabilities:credit:amex  -$60.00
"));
    let store = GleanStore::from_dir(dir.path()).unwrap();
    let all = store.export_transactions(Some(2026), None).unwrap();
    assert!(
        all.iter().find(|t| t.id == uid(A)).unwrap().transfer_pair.is_some(),
        "fixture must actually carry the pair tag, or the guard under test is never reached"
    );
    let pairs = store.detect_duplicates(2026).unwrap();
    assert!(
        pairs.is_empty(),
        "a linked transfer is already resolved and must not be re-offered as a \
         partner for a third row; got {pairs:?}"
    );
}

// ── void_duplicates: the batch apply is all-or-nothing ─────────────────────

const C: &str = "cccccccc-cccc-4ccc-cccc-cccccccccccc";
const D: &str = "dddddddd-dddd-4ddd-dddd-dddddddddddd";

/// Two actionable pairs, one per journal file.
fn two_pair_dir() -> tempfile::TempDir {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), toml_with_precedence(&[])).unwrap();
    write_bs_journal(dir.path(), "march.journal", &format!("\
2026-03-01 * PAYMENT TO AMEX
    ; glean-id: {A}
    ; glean-import-source: chase-checking-csv
    ; glean-import-file: /s/chase.csv
    liabilities:credit:amex  $500.00
    assets:checking:chase   -$500.00

2026-03-02 ! AUTOPAY PAYMENT - THANK YOU
    ; glean-id: {B}
    ; glean-import-source: amex-csv
    ; glean-import-file: /s/amex.csv
    liabilities:credit:amex  $500.00
    assets:checking:chase   -$500.00
"));
    write_bs_journal(dir.path(), "april.journal", &format!("\
2026-04-01 * PAYMENT TO AMEX
    ; glean-id: {C}
    ; glean-import-source: chase-checking-csv
    ; glean-import-file: /s/chase-apr.csv
    liabilities:credit:amex  $250.00
    assets:checking:chase   -$250.00

2026-04-02 ! AUTOPAY PAYMENT - THANK YOU
    ; glean-id: {D}
    ; glean-import-source: amex-csv
    ; glean-import-file: /s/amex-apr.csv
    liabilities:credit:amex  $250.00
    assets:checking:chase   -$250.00
"));
    dir
}

/// `--detect` used to apply its preview one `void_duplicate` at a time, each
/// call rebuilding the cache and the next one acting on stale pairs; a refusal
/// halfway through left the journal already changed and printed nothing. One
/// call, one write, one rebuild.
#[test]
fn f3_void_duplicates_applies_every_pair_in_one_write() {
    let dir = two_pair_dir();
    let mut store = GleanStore::from_dir(dir.path()).unwrap();
    let pairs = store.detect_duplicates(2026).unwrap();
    assert_eq!(pairs.len(), 2);

    assert_eq!(store.void_duplicates(&pairs).unwrap(), 2);

    for f in ["march.journal", "april.journal"] {
        let text = fs::read_to_string(dir.path().join(f)).unwrap();
        assert!(text.contains("; glean-void:"), "{f} was not written:\n{text}");
    }
    let left = store.export_transactions(Some(2026), None).unwrap();
    let mut ids: Vec<Uuid> = left.iter().map(|t| t.id).collect();
    ids.sort();
    assert_eq!(ids, vec![uid(A), uid(C)], "only the two kept sides survive");
}

/// A blocker anywhere in the list refuses the whole list, before anything is
/// written — including the pairs that were fine.
#[test]
fn f3_void_duplicates_refuses_the_whole_list_when_one_pair_is_blocked() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), toml_with_precedence(&[])).unwrap();
    write_bs_journal(dir.path(), "march.journal", &format!("\
2026-03-01 * PAYMENT TO AMEX
    ; glean-id: {A}
    ; glean-import-source: chase-checking-csv
    ; glean-import-file: /s/chase.csv
    liabilities:credit:amex  $500.00
    assets:checking:chase   -$500.00

2026-03-02 ! AUTOPAY PAYMENT - THANK YOU
    ; glean-id: {B}
    ; glean-import-source: amex-csv
    ; glean-import-file: /s/amex.csv
    liabilities:credit:amex  $500.00
    assets:checking:chase   -$500.00
"));
    write_bs_journal(dir.path(), "april.journal", &format!("\
2026-04-01 * AUTOPAY
    ; glean-id: {C}
    ; glean-import-source: citi-csv
    ; glean-import-file: /s/citi-1.csv
    liabilities:credit:citi  $300.00
    liabilities:credit:citi  -$300.00

2026-04-02 ! AUTOPAY
    ; glean-id: {D}
    ; glean-import-source: citi-csv
    ; glean-import-file: /s/citi-2.csv
    liabilities:credit:citi  $300.00
    liabilities:credit:citi  -$300.00
"));
    let before: Vec<String> = ["march.journal", "april.journal"]
        .iter()
        .map(|f| fs::read_to_string(dir.path().join(f)).unwrap())
        .collect();

    let mut store = GleanStore::from_dir(dir.path()).unwrap();
    let pairs = store.detect_duplicates(2026).unwrap();
    assert_eq!(pairs.len(), 2);
    assert!(pairs[0].blocker.is_none() && pairs[1].blocker.is_some(), "{pairs:?}");

    let err = store.void_duplicates(&pairs).unwrap_err();
    assert!(matches!(err, GleanError::ValidationError(_)), "{err:?}");

    for (f, was) in ["march.journal", "april.journal"].iter().zip(&before) {
        assert_eq!(&fs::read_to_string(dir.path().join(f)).unwrap(), was,
            "{f} must be byte-identical: a blocked pair writes nothing at all");
    }
}

// ── configurable duplicate-detection window ────────────────────────────────
//
// Card issuers post a payment 2-3 days after the bank debits it, so real
// payoff pairs sit outside the default ±1-day window. `[void] window_days`
// (default 1) widens both passes; `detect_duplicates_with_window` overrides
// it for one call — the engine behind `glean void --detect --window`.

/// Two days apart: past the default 1-day window, but within an explicit 2.
#[test]
fn window_default_is_one_day() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), toml_with_precedence(&[])).unwrap();
    write_bs_journal(dir.path(), "march.journal", &format!("\
2026-03-01 * PAYMENT TO AMEX
    ; glean-id: {A}
    ; glean-import-source: chase-checking-csv
    ; glean-import-file: /s/chase.csv
    liabilities:credit:amex  $500.00
    assets:checking:chase   -$500.00

2026-03-03 ! AUTOPAY PAYMENT - THANK YOU
    ; glean-id: {B}
    ; glean-import-source: amex-csv
    ; glean-import-file: /s/amex.csv
    liabilities:credit:amex  $500.00
    assets:checking:chase   -$500.00
"));
    let store = GleanStore::from_dir(dir.path()).unwrap();
    assert!(
        store.detect_duplicates(2026).unwrap().is_empty(),
        "2 days apart must miss the default 1-day window"
    );
    let pairs = store.detect_duplicates_with_window(2026, 2).unwrap();
    assert_eq!(pairs.len(), 1);
    assert_eq!(pairs[0].kind, DuplicateKind::Categorized);
}

/// The one-sided pass (bank side categorized, card side still
/// `*:uncategorized`) honours the same window as the categorized pass.
#[test]
fn window_applies_to_the_one_sided_pass() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), toml_with_precedence(&[])).unwrap();
    write_bs_journal(dir.path(), "march.journal", &format!("\
2026-03-01 * PAYMENT TO AMEX
    ; glean-id: {A}
    ; glean-import-source: chase-checking-csv
    liabilities:credit:amex  $500.00
    assets:checking:chase   -$500.00

2026-03-04 ! AUTOPAY PAYMENT - THANK YOU
    ; glean-id: {B}
    ; glean-import-source: amex-csv
    liabilities:credit:amex  $500.00
    income:uncategorized    -$500.00
"));
    let store = GleanStore::from_dir(dir.path()).unwrap();
    assert!(
        store.detect_duplicates(2026).unwrap().is_empty(),
        "3 days apart must miss the default 1-day window"
    );
    let pairs = store.detect_duplicates_with_window(2026, 3).unwrap();
    assert_eq!(pairs.len(), 1);
    assert_eq!(pairs[0].kind, DuplicateKind::OneSided);
}

/// `window_days = 0` means same day only — even the default 1-day window is
/// too wide for it.
#[test]
fn window_zero_means_same_day() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), toml_with_precedence(&[])).unwrap();
    write_bs_journal(dir.path(), "march.journal", &format!("\
2026-03-01 * PAYMENT TO AMEX
    ; glean-id: {A}
    ; glean-import-source: chase-checking-csv
    liabilities:credit:amex  $500.00
    assets:checking:chase   -$500.00

2026-03-02 ! AUTOPAY PAYMENT - THANK YOU
    ; glean-id: {B}
    ; glean-import-source: amex-csv
    liabilities:credit:amex  $500.00
    assets:checking:chase   -$500.00
"));
    let store = GleanStore::from_dir(dir.path()).unwrap();
    assert!(
        store.detect_duplicates_with_window(2026, 0).unwrap().is_empty(),
        "1 day apart must miss a same-day-only window"
    );
    assert_eq!(
        store.detect_duplicates(2026).unwrap().len(), 1,
        "the default 1-day window must still find it"
    );
}

/// `[void] window_days` in glean.toml is what `detect_duplicates` (no
/// override) actually uses.
#[test]
fn window_from_config() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), toml_with_window(3)).unwrap();
    write_bs_journal(dir.path(), "march.journal", &format!("\
2026-03-01 * PAYMENT TO AMEX
    ; glean-id: {A}
    ; glean-import-source: chase-checking-csv
    liabilities:credit:amex  $500.00
    assets:checking:chase   -$500.00

2026-03-04 ! AUTOPAY PAYMENT - THANK YOU
    ; glean-id: {B}
    ; glean-import-source: amex-csv
    liabilities:credit:amex  $500.00
    assets:checking:chase   -$500.00
"));
    let store = GleanStore::from_dir(dir.path()).unwrap();
    assert_eq!(store.get_config().void.window_days, 3);
    let pairs = store.detect_duplicates(2026).unwrap();
    assert_eq!(pairs.len(), 1, "the configured 3-day window must find the pair");
}

/// The cap is enforced at load, before any journal is even read.
#[test]
fn window_over_31_is_a_config_error() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), toml_with_window(32)).unwrap();
    let err = match GleanStore::from_dir(dir.path()) {
        Ok(_) => panic!("from_dir must refuse window_days > 31"),
        Err(e) => e,
    };
    let rendered = err.to_string();
    assert!(matches!(err, GleanError::ConfigError(_)), "expected a ConfigError, got {rendered}");
    assert!(rendered.contains("window_days"), "{rendered}");
}
