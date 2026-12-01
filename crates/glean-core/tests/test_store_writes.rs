//! WP-31 c+e: the journal write primitive, the `.glean/lock` directory lock,
//! and the staleness fingerprint.
//!
//! These tests pin three properties the rest of the suite cannot see:
//!
//! - a mutation glean makes itself never looks like an external change
//!   (`is_stale` stays false), so the GUI can stop throwing its cache away
//!   after every write;
//! - a change made *under* a live store (Syncthing, a second glean, a text
//!   editor) is detected, and `reload_if_stale` rebuilds exactly once;
//! - a multi-file rewrite is all-or-nothing — the failure the two-write
//!   `link_transfer` used to have, where journal A was already on disk when
//!   journal B was refused;
//! - two processes cannot rewrite the same data directory at the same time.

use glean_core::dir_lock::DirLock;
use glean_core::error::GleanError;
use glean_core::store::{CategorizationRule, GleanStore, ReviewItem};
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

const TX_A: &str = "aaaaaaaa-aaaa-4aaa-aaaa-aaaaaaaaaaaa";
const TX_B: &str = "bbbbbbbb-bbbb-4bbb-bbbb-bbbbbbbbbbbb";

/// One pending transaction, ready to be marked reviewed.
const PENDING_JOURNAL: &str = "2026-03-05 ! Corner Grocery
    ; glean-id: aaaaaaaa-aaaa-4aaa-aaaa-aaaaaaaaaaaa
    expenses:food:groceries              $127.43  ; made-up amount
    assets:checking:chase              -$127.43  ; made-up amount
";

// ── (a) a mutation of our own is not a staleness signal ─────────────────────

#[test]
fn is_stale_false_after_own_mutation() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), minimal_toml()).unwrap();
    fs::write(dir.path().join("march.journal"), PENDING_JOURNAL).unwrap();

    let mut store = GleanStore::from_dir(dir.path()).unwrap();
    assert!(
        !store.is_stale().unwrap(),
        "a freshly loaded store must not report itself stale"
    );

    let tx_a: uuid::Uuid = TX_A.parse().unwrap();
    store.mark_reviewed(tx_a).unwrap();

    assert!(
        !store.is_stale().unwrap(),
        "glean's own write must refresh the fingerprint, not trip it — \
         otherwise every mutation forces a full re-parse of the corpus"
    );
}

// ── (b) somebody else's edit is ───────────────────────────────────────────

#[test]
fn is_stale_true_after_external_edit() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), minimal_toml()).unwrap();
    let journal = dir.path().join("march.journal");
    fs::write(&journal, PENDING_JOURNAL).unwrap();

    let mut store = GleanStore::from_dir(dir.path()).unwrap();
    assert!(!store.is_stale().unwrap());

    // Somebody else (Syncthing, a text editor, a second glean) appends to the
    // journal under a live store.
    let mut text = fs::read_to_string(&journal).unwrap();
    text.push_str("\n; edited outside glean\n");
    fs::write(&journal, &text).unwrap();

    assert!(
        store.is_stale().unwrap(),
        "an external edit to a tracked journal must be detected"
    );
    assert!(
        store.reload_if_stale().unwrap(),
        "reload_if_stale must report that it rebuilt"
    );
    assert!(
        !store.is_stale().unwrap(),
        "the rebuild must retake the fingerprint"
    );
    assert!(
        !store.reload_if_stale().unwrap(),
        "a second reload with nothing changed must be a no-op"
    );
}

// ── (b2) a conflict copy appearing is an external change too ────────────────

#[test]
fn is_stale_true_when_a_conflict_file_appears() {
    // The Syncthing case the fingerprint alone cannot see: the pull leaves the
    // local original byte-identical and drops the *other* device's version
    // beside it as `*.sync-conflict-*`. `collect_journal_files` excludes those
    // names on purpose (they are not journals to parse), so every tracked file
    // still fingerprints the same and a fingerprint-only `is_stale` answers
    // false — leaving the dashboard's conflict count and the Conflicts screen
    // showing the state at startup until the user restarts glean.
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), minimal_toml()).unwrap();
    let journal = dir.path().join("march.journal");
    fs::write(&journal, PENDING_JOURNAL).unwrap();

    let mut store = GleanStore::from_dir(dir.path()).unwrap();
    assert!(!store.is_stale().unwrap());
    assert!(store.conflict_files().is_empty());

    // Syncthing drops the peer's copy beside the untouched original.
    let conflict = dir.path().join("march.sync-conflict-20260101-000000-ABC.journal");
    fs::copy(&journal, &conflict).unwrap();

    assert!(
        store.is_stale().unwrap(),
        "a conflict copy appearing must be detected — the tracked bytes are \
         unchanged, so only the conflict set says so"
    );
    assert!(
        store.reload_if_stale().unwrap(),
        "reload_if_stale must report that it rebuilt"
    );
    assert_eq!(
        store.conflict_files().len(),
        1,
        "the rebuild must adopt the new conflict set, not just retake the fingerprint"
    );
    assert!(
        !store.is_stale().unwrap(),
        "and having adopted it, settle"
    );

    // The other direction: the user resolves it outside glean (or Syncthing
    // takes it back), and the store must notice that too.
    fs::remove_file(&conflict).unwrap();
    assert!(
        store.is_stale().unwrap(),
        "a conflict copy disappearing is the same kind of change"
    );
    assert!(store.reload_if_stale().unwrap());
    assert!(
        store.conflict_files().is_empty(),
        "the Conflicts screen must empty out without a restart"
    );
    assert!(!store.is_stale().unwrap());
}

// ── (c) a multi-file rewrite is all-or-nothing ──────────────────────────────

#[test]
fn rewrite_journals_is_all_or_nothing() {
    // `link_transfer` is the only mutation that rewrites two journal files, so
    // it is where the primitive's all-or-nothing contract is observable from
    // outside the crate. Journal B is emptied out from under the store after
    // the cache is built, so B's rewrite fails while A's succeeds in memory.
    // A must be byte-identical to what it was before the call.
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), minimal_toml()).unwrap();

    let journal_a = dir.path().join("a.journal");
    let journal_b = dir.path().join("b.journal");
    fs::write(
        &journal_a,
        "2026-03-01 ! CC Payment A
    ; glean-id: aaaaaaaa-aaaa-4aaa-aaaa-aaaaaaaaaaaa
    liabilities:credit:chase-sapphire  $500.00
    assets:checking:chase             -$500.00
",
    )
    .unwrap();
    fs::write(
        &journal_b,
        "2026-03-02 ! CC Payment B
    ; glean-id: bbbbbbbb-bbbb-4bbb-bbbb-bbbbbbbbbbbb
    liabilities:credit:chase-sapphire  $500.00
    assets:checking:chase             -$500.00
",
    )
    .unwrap();

    let mut store = GleanStore::from_dir(dir.path()).unwrap();
    let before_a = fs::read_to_string(&journal_a).unwrap();

    // Remove the transaction B's rewrite needs to find, so the second
    // transform errors while the first has already produced its new text.
    fs::write(&journal_b, "; nothing here any more\n").unwrap();

    let tx_a: uuid::Uuid = TX_A.parse().unwrap();
    let tx_b: uuid::Uuid = TX_B.parse().unwrap();
    let err = store.link_transfer(tx_a, tx_b).unwrap_err();
    assert!(
        matches!(err, GleanError::NotFound(_) | GleanError::ParseError { .. }),
        "the failing transform's error must propagate, got {err:?}"
    );

    assert_eq!(
        fs::read_to_string(&journal_a).unwrap(),
        before_a,
        "when any transform fails, no file may be written — journal A must be \
         byte-identical to before the call"
    );
}

// ── (d) the directory lock actually excludes ────────────────────────────────

#[test]
fn dir_lock_is_exclusive() {
    // Deliberately NOT a second thread: `flock(2)` attaches the lock to the
    // *open file description*, so two independent `DirLock::open` handles
    // conflict inside one process exactly as two processes would — and the
    // test stays deterministic instead of depending on thread scheduling. A
    // blocking `acquire` here would hang rather than fail, so the contention
    // probe is the non-blocking `try_acquire`.
    let dir = tempdir().unwrap();

    let mut first = DirLock::open(dir.path()).unwrap();
    let held = first.acquire().unwrap();

    let mut second = DirLock::open(dir.path()).unwrap();
    match second.try_acquire() {
        Err(GleanError::Locked { path }) => {
            assert!(
                path.contains("lock"),
                "the Locked error must name the lock file, got {path:?}"
            );
        }
        Err(other) => panic!("expected GleanError::Locked, got {other:?}"),
        Ok(_) => panic!("a second acquire must not succeed while the lock is held"),
    }

    // Releasing lets the next waiter in.
    drop(held);
    assert!(
        second.try_acquire().is_ok(),
        "the lock must be released when its guard is dropped"
    );

    assert!(
        dir.path().join(".glean").join("lock").exists(),
        "the lock lives at <journal_dir>/.glean/lock"
    );
}

// ── (e) the migration is complete: no mutation leaks past the primitive ─────

/// The regression this file exists to prevent from creeping back: a write site
/// that does its own `read_to_string` → transform → `atomic_write` without
/// refreshing the fingerprint. Such a site works — and then makes the store
/// report itself stale forever after, which is exactly the "throw the cache
/// away and re-parse everything" behaviour WP-31 is removing.
///
/// One store, one data directory, every mutation in turn. `is_stale()` must be
/// false after each of them, and the assertion names the one that broke.
///
/// Its blind spot is the case it is aimed at: a *new* write site added later
/// that neither rebuilds the cache nor refreshes the fingerprint will not be
/// caught unless somebody also adds it to this list. The list is a checklist,
/// not a discovery mechanism — nothing here enumerates `GleanStore`'s mutating
/// methods, so a method that is never called below is never tested below.
#[test]
fn every_mutation_leaves_the_store_fresh() {
    use rust_decimal_macros::dec;

    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), minimal_toml()).unwrap();
    fs::write(
        dir.path().join("march.journal"),
        "2026-03-05 ! Corner Grocery
    ; glean-id: aaaaaaaa-aaaa-4aaa-aaaa-aaaaaaaaaaaa
    expenses:uncategorized               $127.43  ; made-up amount
    assets:checking:chase              -$127.43  ; made-up amount

2026-03-06 ! Transfer out
    ; glean-id: bbbbbbbb-bbbb-4bbb-bbbb-bbbbbbbbbbbb
    liabilities:credit:chase-sapphire    $50.00
    assets:checking:chase               -$50.00

2026-03-07 ! Transfer in
    ; glean-id: cccccccc-cccc-4ccc-bccc-cccccccccccc
    liabilities:credit:chase-sapphire    $50.00
    assets:checking:chase               -$50.00
",
    )
    .unwrap();

    let mut store = GleanStore::from_dir(dir.path()).unwrap();
    let tx_a: uuid::Uuid = TX_A.parse().unwrap();
    let tx_b: uuid::Uuid = TX_B.parse().unwrap();
    let tx_c: uuid::Uuid = "cccccccc-cccc-4ccc-bccc-cccccccccccc".parse().unwrap();

    let check = |store: &GleanStore, what: &str| {
        assert!(
            !store.is_stale().unwrap(),
            "{what} left the store looking stale — its write does not go \
             through the primitive, or does not refresh the fingerprint"
        );
    };

    store.add_tags(tx_a, &["kid:emma".to_string()]).unwrap();
    check(&store, "add_tags");

    store.set_notes(tx_a, "bulk run").unwrap();
    check(&store, "set_notes");

    store
        .recategorize_posting(tx_a, "expenses:uncategorized", "expenses:food:groceries")
        .unwrap();
    check(&store, "recategorize_posting");

    store.mark_reviewed(tx_a).unwrap();
    check(&store, "mark_reviewed");

    store.declare_account("assets:checking:ally").unwrap();
    check(&store, "declare_account");

    store
        .update_config(&glean_core::store::ConfigPatch {
            tithing_rate: Some(dec!(0.12)),
            ..Default::default()
        })
        .unwrap();
    check(&store, "update_config");

    store
        .add_transaction(
            chrono::NaiveDate::from_ymd_opt(2026, 3, 9).unwrap(),
            "Hardware store",
            dec!(19.99), // made-up amount
            "assets:checking:chase",
            "expenses:home",
            None,
        )
        .unwrap();
    check(&store, "add_transaction");

    store.link_transfer(tx_b, tx_c).unwrap();
    check(&store, "link_transfer");

    store.link_reimbursement(tx_c, tx_b).unwrap();
    check(&store, "link_reimbursement");

    store
        .reconcile_account(
            "assets:checking:chase",
            chrono::NaiveDate::from_ymd_opt(2026, 3, 31).unwrap(),
            store
                .get_account_balance(
                    "assets:checking:chase",
                    chrono::NaiveDate::from_ymd_opt(2026, 3, 31).unwrap(),
                )
                .unwrap(),
        )
        .unwrap();
    check(&store, "reconcile_account");

    store
        .mark_reviewed_many(&[ReviewItem { tx_id: tx_a, tags: vec!["run:bulk".to_string()] }])
        .unwrap();
    check(&store, "mark_reviewed_many");

    let rule = CategorizationRule {
        payee_contains: Some("CORNER GROCERY".to_string()),
        payee_regex:    None,
        account:        "expenses:food:groceries".to_string(),
        direction:      None,
    };
    store.set_categorization_rule(None, rule.clone()).unwrap();
    check(&store, "set_categorization_rule");

    store.remove_categorization_rule(&rule).unwrap();
    check(&store, "remove_categorization_rule");
}

// ── (f) WP-31b: the bulk methods, seen from outside ─────────────────────────
//
// The write *count* is pinned by unit tests beside the counter in
// `src/store.rs` — nothing on disk records how many times a file was
// rewritten, so an integration test cannot see it. What it can see is what
// one-write-per-file buys: a batch that refuses leaves the journal exactly as
// it found it, instead of stopping halfway with the earlier rows already
// approved.

/// Two pending transactions in one journal.
const TWO_PENDING: &str = "2026-03-05 ! Corner Grocery
    ; glean-id: aaaaaaaa-aaaa-4aaa-aaaa-aaaaaaaaaaaa
    expenses:food:groceries              $127.43  ; made-up amount
    assets:checking:chase              -$127.43  ; made-up amount

2026-03-06 ! Corner Cafe
    ; glean-id: bbbbbbbb-bbbb-4bbb-bbbb-bbbbbbbbbbbb
    expenses:food:coffee                  $4.50
    assets:checking:chase                -$4.50
";

fn two_pending_store() -> (tempfile::TempDir, std::path::PathBuf, GleanStore) {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), minimal_toml()).unwrap();
    let journal = dir.path().join("march.journal");
    fs::write(&journal, TWO_PENDING).unwrap();
    let store = GleanStore::from_dir(dir.path()).unwrap();
    (dir, journal, store)
}

#[test]
fn mark_reviewed_many_rejects_bad_tag_without_writing() {
    let (_dir, journal, mut store) = two_pending_store();
    let tx_a: uuid::Uuid = TX_A.parse().unwrap();
    let tx_b: uuid::Uuid = TX_B.parse().unwrap();

    let err = store
        .mark_reviewed_many(&[
            ReviewItem { tx_id: tx_a, tags: vec!["kid:emma".to_string()] },
            ReviewItem { tx_id: tx_b, tags: vec!["not a tag".to_string()] },
        ])
        .unwrap_err();

    assert!(
        matches!(err, GleanError::ValidationError(_)),
        "a malformed tag is a validation error, got {err:?}"
    );
    assert!(
        format!("{err}").contains(TX_B),
        "the message must name the transaction the bad tag came from, so the \
         user knows which row to fix; got {err}"
    );
    assert_eq!(
        fs::read_to_string(&journal).unwrap(),
        TWO_PENDING,
        "validation runs over the whole batch before anything is read or \
         written — the first row must not already be approved on disk"
    );
    assert_eq!(
        store.unreviewed_transactions(None, None).unwrap().len(),
        2,
        "and the cache must agree that nothing was approved"
    );
    assert!(!store.is_stale().unwrap());
}

#[test]
fn mark_reviewed_many_merges_a_repeated_ids_tags() {
    // One transaction named twice is one write and one entry — but the tags on
    // both entries are what the caller typed, and dropping the second set
    // silently would lose data no error ever mentioned.
    let (_dir, journal, mut store) = two_pending_store();
    let tx_a: uuid::Uuid = TX_A.parse().unwrap();

    let n = store
        .mark_reviewed_many(&[
            ReviewItem { tx_id: tx_a, tags: vec!["kid:emma".to_string()] },
            ReviewItem { tx_id: tx_a, tags: vec!["trip:utah".to_string(), "kid:emma".to_string()] },
        ])
        .unwrap();

    assert_eq!(n, 1, "one transaction, however many times it was named");
    let content = fs::read_to_string(&journal).unwrap();
    for tag in ["kid:emma", "trip:utah"] {
        assert!(content.contains(tag), "{tag} must reach the journal; got:\n{content}");
    }
    assert_eq!(
        content.matches("kid:emma").count(),
        2,
        "once per posting of the one transaction, not once per entry that asked          for it; got:\n{content}"
    );
    assert_eq!(store.transactions_with_tag("trip:utah").unwrap().len(), 1);
}

#[test]
fn mark_reviewed_many_validates_tags_before_it_looks_any_id_up() {
    // The order the doc comment promises: *every* tag is checked before the
    // first `get_journal_file`. An unknown id sits ahead of the bad tag here,
    // so a check that ran per transaction would report "not found" for row 1
    // and never reach the typo the user actually has to fix.
    let (_dir, journal, mut store) = two_pending_store();
    let unknown: uuid::Uuid = "dddddddd-dddd-4ddd-bddd-dddddddddddd".parse().unwrap();
    let tx_b: uuid::Uuid = TX_B.parse().unwrap();

    let err = store
        .mark_reviewed_many(&[
            ReviewItem { tx_id: unknown, tags: vec![] },
            ReviewItem { tx_id: tx_b, tags: vec!["kid emma".to_string()] },
        ])
        .unwrap_err();

    assert!(
        matches!(err, GleanError::ValidationError(_)),
        "the tag error must beat the not-found, got {err:?}"
    );
    assert!(format!("{err}").contains(TX_B), "and must name the row to fix; got {err}");
    assert_eq!(fs::read_to_string(&journal).unwrap(), TWO_PENDING);
}

#[test]
fn mark_reviewed_many_is_all_or_nothing_across_the_batch() {
    // The failure a per-transaction loop could not avoid: row 1 is written,
    // row 2 is refused, and the user is told the operation failed while half
    // of it stands. Row 2's entry is removed from the file under the store, so
    // its transform fails after row 1's has already produced its new text.
    let (_dir, journal, mut store) = two_pending_store();
    let tx_a: uuid::Uuid = TX_A.parse().unwrap();
    let tx_b: uuid::Uuid = TX_B.parse().unwrap();

    let only_a = TWO_PENDING.split("\n\n").next().unwrap().to_string();
    fs::write(&journal, &only_a).unwrap();

    let err = store
        .mark_reviewed_many(&[
            ReviewItem { tx_id: tx_a, tags: vec![] },
            ReviewItem { tx_id: tx_b, tags: vec![] },
        ])
        .unwrap_err();
    assert!(
        matches!(err, GleanError::NotFound(_) | GleanError::ParseError { .. }),
        "the failing transform's error must propagate, got {err:?}"
    );
    assert_eq!(
        fs::read_to_string(&journal).unwrap(),
        only_a,
        "one write per file means one all-or-nothing write: the first row must \
         still be pending (!) on disk"
    );
}

#[test]
fn recategorize_many_is_all_or_nothing_across_the_batch() {
    let (_dir, journal, mut store) = two_pending_store();
    let tx_a: uuid::Uuid = TX_A.parse().unwrap();
    let tx_b: uuid::Uuid = TX_B.parse().unwrap();

    let only_a = TWO_PENDING.split("\n\n").next().unwrap().to_string();
    fs::write(&journal, &only_a).unwrap();

    let err = store
        .recategorize_many(&[tx_a, tx_b], "expenses:household")
        .unwrap_err();
    assert!(
        matches!(err, GleanError::NotFound(_) | GleanError::ParseError { .. }),
        "the failing transform's error must propagate, got {err:?}"
    );
    assert_eq!(
        fs::read_to_string(&journal).unwrap(),
        only_a,
        "a bulk categorize that reports failure must leave the journal \
         byte-identical — it used to write one transaction at a time"
    );
}

// ── (g) WP-04: per-rule config operations ──────────────────────────────────
//
// The GUI's Rules screen used to send the whole rules array back on every
// edit, so a rule added anywhere else between its load and its save was
// erased. These four methods address a rule by its *content*: an index
// composed against a list that has since shifted would silently hit the
// neighbouring rule, whereas a stale `previous` is refused outright. Every one
// of them re-reads glean.toml under the directory lock before matching.

fn rule(payee: &str, account: &str) -> CategorizationRule {
    CategorizationRule {
        payee_contains: Some(payee.to_string()),
        payee_regex:    None,
        account:        account.to_string(),
        direction:      None,
    }
}

fn rules_on_disk(config_path: &std::path::Path) -> Vec<CategorizationRule> {
    let text = fs::read_to_string(config_path).unwrap();
    glean_core::parser::config::parse_config_str(&text).unwrap().rules
}

fn config_store() -> (tempfile::TempDir, std::path::PathBuf, GleanStore) {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), minimal_toml()).unwrap();
    fs::write(dir.path().join("march.journal"), PENDING_JOURNAL).unwrap();
    let store = GleanStore::from_dir(dir.path()).unwrap();
    let config_path = store.config_path().to_path_buf();
    (dir, config_path, store)
}

#[test]
fn set_rule_appends_and_replaces() {
    let (dir, config_path, mut store) = config_store();

    let grocery = rule("CORNER GROCERY", "expenses:food:groceries");
    let cafe = rule("CORNER CAFE", "expenses:food:coffee");
    assert_eq!(store.set_categorization_rule(None, grocery.clone()).unwrap(), 0);
    assert_eq!(store.set_categorization_rule(None, cafe.clone()).unwrap(), 1);

    // Replace the FIRST one by content, not by position.
    let moved = rule("CORNER GROCERY", "expenses:household");
    assert_eq!(
        store.set_categorization_rule(Some(&grocery), moved.clone()).unwrap(),
        0,
        "the replacement lands where the rule it replaces was"
    );

    let on_disk = rules_on_disk(&config_path);
    assert_eq!(on_disk, vec![moved, cafe], "the other rule is untouched");
    assert_eq!(
        store.get_config().rules.len(),
        2,
        "the in-memory config adopts what was written"
    );
    GleanStore::from_dir(dir.path()).expect("what the rule writer wrote, from_dir must open");
}

#[test]
fn set_rule_refuses_an_exact_duplicate_append() {
    // The Rules screen adds through this arm and has no duplicate check of its
    // own, so appending blindly would let a user type a rule they already have
    // — and the ambiguity refusal then locks BOTH copies away from the GUI.
    let (_dir, config_path, mut store) = config_store();
    let grocery = rule("CORNER GROCERY", "expenses:food:groceries");
    store.set_categorization_rule(None, grocery.clone()).unwrap();
    let before = fs::read_to_string(&config_path).unwrap();

    let err = store.set_categorization_rule(None, grocery.clone()).unwrap_err();
    assert!(
        matches!(&err, GleanError::ValidationError(m)
            if m == "an identical rule already exists"),
        "got {err:?}"
    );
    assert_eq!(
        fs::read_to_string(&config_path).unwrap(),
        before,
        "the refusal writes nothing"
    );
    assert_eq!(
        rules_on_disk(&config_path),
        vec![grocery.clone()],
        "still exactly one rule"
    );

    // Deep equality over all four fields, not the (payee, account) pair
    // `add_categorization_rule` treats as a duplicate: same payee and same
    // account, differing only in `direction`, is a rule of its own.
    let directed = CategorizationRule {
        direction: Some("outflow".to_string()),
        ..grocery.clone()
    };
    store.set_categorization_rule(None, directed.clone()).unwrap();
    assert_eq!(rules_on_disk(&config_path), vec![grocery, directed]);
}

#[test]
fn set_rule_refuses_a_replace_that_duplicates_another_rule() {
    // The append arm refuses an exact duplicate because two identical
    // `[[rules]]` make BOTH un-editable and un-deletable from the GUI (the
    // ambiguity refusal). Editing rule B until it equals rule A walks in the
    // same door: the replace arm assigns without looking at its neighbours, so
    // the lockout the append guard prevents is one keystroke away.
    let (_dir, config_path, mut store) = config_store();
    let a = rule("CORNER GROCERY", "expenses:food:groceries");
    let b = rule("CORNER CAFE", "expenses:food:coffee");
    store.set_categorization_rule(None, a.clone()).unwrap();
    store.set_categorization_rule(None, b.clone()).unwrap();
    let before = fs::read_to_string(&config_path).unwrap();

    // Edit B into A.
    let err = store.set_categorization_rule(Some(&b), a.clone()).unwrap_err();
    assert!(
        matches!(&err, GleanError::ValidationError(m)
            if m == "an identical rule already exists"),
        "the same sentence the append arm gives; got {err:?}"
    );
    assert_eq!(
        fs::read_to_string(&config_path).unwrap(),
        before,
        "the refusal writes nothing"
    );
    assert_eq!(
        store.get_config().rules,
        vec![a.clone(), b.clone()],
        "and leaves the in-memory config alone"
    );

    // The guard must skip the row being replaced: rewriting a rule with itself
    // (the GUI's "save" on an untouched form) is not a duplicate.
    store
        .set_categorization_rule(Some(&b), b.clone())
        .expect("replacing a rule with itself is not a duplicate");
    assert_eq!(rules_on_disk(&config_path), vec![a, b]);
}

#[test]
fn set_rule_previous_not_found_is_validation_error() {
    let (_dir, config_path, mut store) = config_store();
    store.set_categorization_rule(None, rule("CORNER GROCERY", "expenses:food:groceries")).unwrap();
    let before = fs::read_to_string(&config_path).unwrap();

    // Somebody edited that rule in a text editor since the GUI read it.
    let stale = rule("CORNER GROCERY", "expenses:food:snacks");
    let err = store
        .set_categorization_rule(Some(&stale), rule("CORNER GROCERY", "expenses:household"))
        .unwrap_err();

    assert!(
        matches!(&err, GleanError::ValidationError(m)
            if m == "rule not found — it changed on disk; refresh"),
        "the GUI shows this text verbatim; got {err:?}"
    );
    assert_eq!(
        fs::read_to_string(&config_path).unwrap(),
        before,
        "a refused edit writes nothing"
    );
}

#[test]
fn set_rule_refuses_when_previous_is_ambiguous() {
    // Duplicate rules are legal on disk — `validate_rules` does not reject
    // them — so "the first one deep-equal to `previous`" is not a decision
    // glean is entitled to make on the user's behalf.
    let (_dir, config_path, mut store) = config_store();
    let text = fs::read_to_string(&config_path).unwrap();
    fs::write(
        &config_path,
        format!(
            "{text}\n[[rules]]\npayee_contains = \"CORNER GROCERY\"\naccount = \"expenses:food:groceries\"\n\
             \n[[rules]]\npayee_contains = \"CORNER GROCERY\"\naccount = \"expenses:food:groceries\"\n"
        ),
    )
    .unwrap();
    let before = fs::read_to_string(&config_path).unwrap();

    let dupe = rule("CORNER GROCERY", "expenses:food:groceries");
    let err = store
        .set_categorization_rule(Some(&dupe), rule("CORNER GROCERY", "expenses:household"))
        .unwrap_err();
    assert!(
        matches!(&err, GleanError::ValidationError(m)
            if m == "ambiguous: 2 identical rules; edit glean.toml"),
        "got {err:?}"
    );

    let err = store.remove_categorization_rule(&dupe).unwrap_err();
    assert!(
        matches!(&err, GleanError::ValidationError(m)
            if m == "ambiguous: 2 identical rules; edit glean.toml"),
        "remove refuses the same way, got {err:?}"
    );
    assert_eq!(
        fs::read_to_string(&config_path).unwrap(),
        before,
        "neither refusal may write"
    );
}

#[test]
fn remove_rule_not_found_is_validation_error() {
    let (dir, config_path, mut store) = config_store();
    store.set_categorization_rule(None, rule("CORNER GROCERY", "expenses:food:groceries")).unwrap();
    let before = fs::read_to_string(&config_path).unwrap();

    let err = store
        .remove_categorization_rule(&rule("AMAZON", "expenses:shopping"))
        .unwrap_err();
    assert!(
        matches!(&err, GleanError::ValidationError(m)
            if m == "rule not found — it changed on disk; refresh"),
        "the GUI shows this text verbatim; got {err:?}"
    );
    assert_eq!(fs::read_to_string(&config_path).unwrap(), before);

    // And the one that IS there goes, leaving a config that still opens.
    store
        .remove_categorization_rule(&rule("CORNER GROCERY", "expenses:food:groceries"))
        .unwrap();
    assert!(rules_on_disk(&config_path).is_empty());
    assert!(store.get_config().rules.is_empty());
    GleanStore::from_dir(dir.path()).expect("an empty rules list must still load");
}

#[test]
fn a_config_the_loader_would_reject_is_never_adopted() {
    // The no-op path's hazard: `parse_config_file` checks the currency block
    // and nothing else, so a glean.toml somebody edited into an invalid
    // `direction` parses fine. If a rule write could take its already-exists
    // branch and adopt that parse, the store would be holding a config its own
    // `from_dir` refuses to open — and `direction = "outflows"` is not an inert
    // typo, it used to widen the rule to both directions.
    let (_dir, config_path, mut store) = config_store();
    store
        .add_categorization_rule("CORNER GROCERY", "expenses:food:groceries", None)
        .unwrap();
    let before = store.get_config().rules.clone();

    let edited = fs::read_to_string(&config_path).unwrap().replace(
        "account = \"expenses:food:groceries\"",
        "account = \"expenses:food:groceries\"\ndirection = \"outflows\"",
    );
    fs::write(&config_path, &edited).unwrap();

    // The already-exists branch: nothing to write, everything to refuse.
    let err = store
        .add_categorization_rule("CORNER GROCERY", "expenses:food:groceries", None)
        .unwrap_err();
    assert!(
        format!("{err}").contains("direction"),
        "the loader's own complaint must come back, got {err:?}"
    );
    assert_eq!(store.get_config().rules, before, "self.config must not move");
    assert_eq!(
        fs::read_to_string(&config_path).unwrap(),
        edited,
        "and nothing may be written"
    );
    assert!(
        GleanStore::from_dir(_dir.path()).is_err(),
        "control: this really is a config from_dir refuses — if it opens, the          test is asserting nothing"
    );
}

#[test]
fn rules_edited_elsewhere_are_not_clobbered() {
    // Two glean processes on one data directory. B loaded first, so its
    // in-memory rules list predates A's addition; composing the new list from
    // that list would erase A's rule. B must build it from what is on disk,
    // under the lock.
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), minimal_toml()).unwrap();
    fs::write(dir.path().join("march.journal"), PENDING_JOURNAL).unwrap();

    let mut b = GleanStore::from_dir(dir.path()).unwrap();
    let mut a = GleanStore::from_dir(dir.path()).unwrap();

    a.add_categorization_rule("AMAZON", "expenses:shopping", None).unwrap();
    b.set_categorization_rule(None, rule("CORNER GROCERY", "expenses:food:groceries")).unwrap();

    let on_disk = rules_on_disk(a.config_path());
    assert_eq!(
        on_disk,
        vec![rule("AMAZON", "expenses:shopping"), rule("CORNER GROCERY", "expenses:food:groceries")],
        "both rules must survive — B's write composed its list from the file, \
         not from the copy it loaded before A wrote; got {on_disk:?}"
    );
}

// ── (f) a CLI write while the desktop app is open ───────────────────────────
//
// Two stores on one data directory: `app` loaded first and stays open (the
// desktop), `cli` is a later process that writes. The app's cache is then
// stale; these pin what its next write and its next read do.

fn app_and_cli() -> (tempfile::TempDir, std::path::PathBuf, GleanStore, GleanStore) {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), minimal_toml()).unwrap();
    let month = dir.path().join("2026");
    fs::create_dir_all(&month).unwrap();
    let journal = month.join("03-march.journal");
    fs::write(&journal, PENDING_JOURNAL).unwrap();
    let app = GleanStore::from_dir(dir.path()).unwrap();
    let cli = GleanStore::from_dir(dir.path()).unwrap();
    (dir, journal, app, cli)
}

fn d(s: &str) -> rust_decimal::Decimal {
    s.parse().unwrap()
}

fn date(s: &str) -> chrono::NaiveDate {
    s.parse().unwrap()
}

fn payees(store: &GleanStore) -> Vec<String> {
    let mut p: Vec<String> = store
        .transactions_in_scope(&glean_core::scope::Scope::everything())
        .unwrap()
        .into_iter()
        .map(|t| t.payee)
        .collect();
    p.sort();
    p
}

#[test]
fn a_stale_app_writing_the_same_journal_keeps_the_cli_row_and_then_sees_it() {
    let (_dir, journal, mut app, mut cli) = app_and_cli();
    cli.add_transaction(date("2026-03-20"), "Corner Bakery", d("8.50"), "assets:checking:chase", "expenses:food:dining", None)
        .unwrap();

    // The app has not looked since: its next write lands in the same file.
    app.mark_reviewed(TX_A.parse().unwrap()).unwrap();

    let text = fs::read_to_string(&journal).unwrap();
    assert!(text.contains("Corner Bakery"), "the CLI's row must survive the app's write:\n{text}");
    assert!(text.contains("2026-03-05 * Corner Grocery"), "the app's own change landed:\n{text}");

    // What the window-focus handler does, then what the screen reads.
    app.reload_if_stale().unwrap();
    assert_eq!(
        payees(&app),
        vec!["Corner Bakery".to_string(), "Corner Grocery".to_string()],
        "the app must see the CLI's row — its own write must not have hidden it"
    );
}

#[test]
fn a_stale_app_writing_another_journal_still_sees_the_cli_row() {
    let (_dir, _journal, mut app, mut cli) = app_and_cli();
    cli.add_transaction(date("2026-04-02"), "Shell Oil", d("40.00"), "assets:checking:chase", "expenses:auto:fuel", None)
        .unwrap();
    app.mark_reviewed(TX_A.parse().unwrap()).unwrap();
    app.reload_if_stale().unwrap();
    assert_eq!(payees(&app), vec!["Corner Grocery".to_string(), "Shell Oil".to_string()]);
}

#[test]
fn a_stale_app_cannot_reconcile_against_a_balance_the_cli_has_changed() {
    let (_dir, journal, mut app, mut cli) = app_and_cli();
    // Checking is −127.43 when the app loads. The CLI books $10 more. // made-up amount
    cli.add_transaction(date("2026-03-20"), "Corner Bakery", d("10.00"), "assets:checking:chase", "expenses:food:dining", None)
        .unwrap();

    // The app (stale) is asked to reconcile at the balance it still shows.
    let r = app.reconcile_account("assets:checking:chase", date("2026-03-31"), d("-127.43")); // made-up amount
    assert!(r.is_err(), "the ledger now says −137.43; a marker for −127.43 would be a lie"); // made-up amount
    assert!(!fs::read_to_string(&journal).unwrap().contains("Reconciliation"));

    // And the balance the ledger really has reconciles.
    app.reconcile_account("assets:checking:chase", date("2026-03-31"), d("-137.43")).unwrap(); // made-up amount
}

#[test]
fn a_stale_app_committing_an_old_import_preview_does_not_book_the_cli_import_twice() {
    // The app previews a statement; before the user confirms, the CLI
    // imports the same statement. The app's preview predates the CLI's
    // rows, so every row in it still looks new.
    let tmp = tempdir().unwrap();
    let data = tmp.path().join("data");
    fs::create_dir_all(&data).unwrap();
    fs::write(data.join("glean.toml"), minimal_toml()).unwrap();
    let csv = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/sample/import/chase_checking.csv");

    let mut app = GleanStore::from_dir(&data).unwrap();
    let preview = app.import_preview(&csv).unwrap();
    let n = preview.new_transactions.len();
    assert!(n > 0);

    let mut cli = GleanStore::from_dir(&data).unwrap();
    let p = cli.import_preview(&csv).unwrap();
    cli.import_commit(&p).unwrap();

    let result = app.import_commit(&preview).unwrap();
    assert_eq!(result.imported_count, 0, "every row is already in the ledger");
    assert_eq!(result.duplicate_count, n);
    let ids: usize = walkdir::WalkDir::new(&data).into_iter().flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "journal"))
        .map(|e| fs::read_to_string(e.path()).unwrap().matches("; glean-id:").count())
        .sum();
    assert_eq!(ids, n, "the statement is booked once");
}
