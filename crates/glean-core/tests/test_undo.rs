//! Law L1 / WP-01: every public mutating `GleanStore` method is one undoable
//! operation, and undo / redo restore the household's files byte for byte.
//!
//! The snapshots here cover **every file under the test root** — the journal
//! dir, `glean.toml`, `accounts.journal` and the `.glean/` sidecars — except
//! the undo history itself, the lock file, and the shared `statements/`
//! archive beside the data dir, which undo deliberately leaves alone (pinned
//! by its own tests at the end of this file). Comparing only the files an undo entry names would be circular: a
//! write site the recorder missed would pass.

use chrono::NaiveDate;
use glean_core::models::config::RecurrenceRule;
use glean_core::models::split::SplitAllocation;
use glean_core::store::{CategorizationRule, ConfigPatch, GleanStore, ReviewItem};
use rust_decimal_macros::dec;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use uuid::Uuid;

const PAYROLL: &str = "10000000-0000-4000-8000-000000000001";
const GROCERY: &str = "10000000-0000-4000-8000-000000000002";
const K401: &str = "10000000-0000-4000-8000-000000000003";
const TITHE: &str = "10000000-0000-4000-8000-000000000004";

fn id(s: &str) -> Uuid {
    Uuid::parse_str(s).unwrap()
}

const ENVELOPES: &str = r#"
[[envelope]]
name = "Groceries"
accounts = ["expenses:food:groceries"]
default_monthly = "400.00"
rollover = true

[[envelope]]
name = "Dining"
accounts = ["expenses:food:dining"]
default_monthly = "100.00"
rollover = true
"#;

/// A fresh data dir under a temp root: the fixture journal, accounts and
/// config (plus two envelopes), and a copy of the Chase and Amazon CSVs
/// outside it.
struct Fixture {
    tmp: tempfile::TempDir,
}

impl Fixture {
    fn new() -> Self {
        let tmp = tempfile::tempdir().unwrap();
        let data = tmp.path().join("data");
        fs::create_dir_all(&data).unwrap();
        for name in ["simple.journal", "accounts.journal"] {
            fs::copy(Path::new("tests/sample").join(name), data.join(name)).unwrap();
        }
        let mut toml = fs::read_to_string("tests/sample/glean.toml").unwrap();
        // The sample config ends in its `[import.accounts]` table, so the
        // extra mapping goes in before the envelope tables.
        toml.push_str("\"amex\" = \"liabilities:credit:amex\"\n");
        toml.push_str(ENVELOPES);
        fs::write(data.join("glean.toml"), toml).unwrap();
        fs::create_dir_all(tmp.path().join("inbox")).unwrap();
        for name in ["chase_checking.csv", "amazon_orders.csv"] {
            fs::copy(
                Path::new("tests/sample/import").join(name),
                tmp.path().join("inbox").join(name),
            )
            .unwrap();
        }
        Self { tmp }
    }
    fn data(&self) -> PathBuf {
        self.tmp.path().join("data")
    }
    fn inbox(&self, name: &str) -> PathBuf {
        self.tmp.path().join("inbox").join(name)
    }
    fn store(&self) -> GleanStore {
        GleanStore::from_dir(&self.data()).unwrap()
    }
    /// Every file under the root except the undo history and the lock.
    fn snapshot(&self) -> BTreeMap<String, Vec<u8>> {
        let mut out = BTreeMap::new();
        for e in walkdir::WalkDir::new(self.tmp.path()).into_iter().flatten() {
            if !e.file_type().is_file() {
                continue;
            }
            let rel = e.path().strip_prefix(self.tmp.path()).unwrap().to_string_lossy().to_string();
            if rel.contains(".glean/undo/") || rel.ends_with(".glean/lock") {
                continue;
            }
            // `../statements/` beside the data dir is a shared archive: other
            // journals in the same parent reuse its files, so undo never
            // deletes or overwrites a copy there (N-15). Its own tests below
            // pin that; byte-for-byte here means everything glean *owns*.
            if rel.starts_with("statements/") {
                continue;
            }
            out.insert(rel, fs::read(e.path()).unwrap());
        }
        out
    }
}

/// Show the first differing file — a byte-diff of a whole map is unreadable.
fn assert_same(a: &BTreeMap<String, Vec<u8>>, b: &BTreeMap<String, Vec<u8>>, what: &str) {
    if a == b {
        return;
    }
    let keys: std::collections::BTreeSet<_> = a.keys().chain(b.keys()).collect();
    for k in keys {
        if a.get(k) != b.get(k) {
            panic!(
                "{what}: {k} differs\n--- expected ---\n{}\n--- actual ---\n{}",
                a.get(k).map(|v| String::from_utf8_lossy(v).to_string()).unwrap_or("<absent>".into()),
                b.get(k).map(|v| String::from_utf8_lossy(v).to_string()).unwrap_or("<absent>".into()),
            );
        }
    }
}

type Op = Box<dyn Fn(&mut GleanStore, &Fixture)>;

fn recurrence(name: &str) -> RecurrenceRule {
    RecurrenceRule {
        name: name.into(),
        amount: "15.00".into(),
        cadence: "monthly".into(),
        day_of_month: Some(3),
        day_of_week: None,
        offset_account: "assets:checking:chase".into(),
        category: "expenses:subscriptions".into(),
        start_date: "2026-01-01".into(),
        end_date: None,
    }
}

/// One card payment seen from both statements — what duplicate detection
/// pairs (the shape `test_transfer.rs` uses), written as the importer would.
fn add_card_payment_pair(f: &Fixture) {
    let path = f.data().join("simple.journal");
    let mut t = fs::read_to_string(&path).unwrap();
    t.push_str("
2026-03-01 * PAYMENT TO AMEX
    ; glean-id: aaaaaaaa-aaaa-4aaa-aaaa-aaaaaaaaaaaa
    ; glean-import-source: chase-checking-csv
    ; glean-import-file: /s/chase.csv
    liabilities:credit:amex  $500.00
    assets:checking:chase   -$500.00

2026-03-02 ! AUTOPAY PAYMENT - THANK YOU
    ; glean-id: bbbbbbbb-bbbb-4bbb-bbbb-bbbbbbbbbbbb
    ; glean-import-source: amex-csv
    ; glean-import-file: /s/amex.csv
    liabilities:credit:amex  $500.00
    assets:checking:chase   -$500.00
");
    fs::write(&path, t).unwrap();
}

fn conflict_path(f: &Fixture) -> PathBuf {
    f.data().join("simple.sync-conflict-20260301-120000-ABCDEFG.journal")
}

/// Every public mutator, each as `(name, setup, the mutation)`. The setup runs
/// first (through the store, so it is recorded too) and the snapshot is taken
/// after it.
fn every_mutator() -> Vec<(&'static str, Op, Op)> {
    fn none() -> Op {
        Box::new(|_, _| {})
    }
    vec![
        ("mark_reviewed", none(), Box::new(|s, _| s.mark_reviewed(id(GROCERY)).unwrap())),
        ("recategorize_posting", none(), Box::new(|s, _| {
            s.recategorize_posting(id(GROCERY), "expenses:food:groceries", "expenses:food:dining").unwrap()
        })),
        ("recategorize_many", none(), Box::new(|s, _| {
            s.recategorize_many(&[id(GROCERY), id(TITHE)], "expenses:travel").unwrap();
        })),
        ("recategorize_and_review", none(), Box::new(|s, _| {
            s.recategorize_and_review(id(GROCERY), "expenses:food:groceries", "expenses:travel").unwrap()
        })),
        ("recategorize_and_tag", none(), Box::new(|s, _| {
            s.recategorize_and_tag(id(GROCERY), "expenses:food:groceries", "expenses:travel", &["trip:sample-2026".into()]).unwrap()
        })),
        ("add_tags", none(), Box::new(|s, _| s.add_tags(id(GROCERY), &["trip:sample-2026".into()]).unwrap())),
        ("add_tags_many", none(), Box::new(|s, _| {
            s.add_tags_many(&[id(GROCERY), id(TITHE)], &["trip:sample-2026".into()]).unwrap();
        })),
        ("remove_tags",
            Box::new(|s, _| { s.add_tags_many(&[id(GROCERY)], &["trip:sample-2026".into()]).unwrap(); }),
            Box::new(|s, _| { s.remove_tags(&[id(GROCERY)], &["trip:sample-2026".into()]).unwrap(); })),
        ("mark_reviewed_with_tags", none(), Box::new(|s, _| {
            s.mark_reviewed_with_tags(id(GROCERY), &["kid:robin".into()]).unwrap()
        })),
        ("mark_reviewed_many", none(), Box::new(|s, _| {
            s.mark_reviewed_many(&[ReviewItem { tx_id: id(GROCERY), tags: vec!["kid:robin".into()] }]).unwrap();
        })),
        ("set_notes", none(), Box::new(|s, _| s.set_notes(id(GROCERY), "bulk run").unwrap())),
        ("split_transaction", none(), Box::new(|s, _| {
            s.split_transaction(GROCERY, vec![
                SplitAllocation { account: "expenses:food:groceries".into(), amount: dec!(100.00), tags: vec![] },
                SplitAllocation { account: "expenses:household".into(), amount: dec!(50.00), tags: vec![] },
            ]).unwrap()
        })),
        ("add_transaction", none(), Box::new(|s, _| {
            s.add_transaction(
                NaiveDate::from_ymd_opt(2026, 4, 2).unwrap(), "Corner Bakery", dec!(12.50), // made-up amount
                "assets:checking:chase", "expenses:food:dining", Some("lunch"),
            ).unwrap();
        })),
        ("void_transaction", none(), Box::new(|s, _| s.void_transaction(id(GROCERY), "duplicate", true).unwrap())),
        ("void_many", none(), Box::new(|s, _| {
            s.void_many(&[id(GROCERY), id(TITHE)], "duplicate", true).unwrap();
        })),
        ("unvoid_transaction",
            Box::new(|s, _| s.void_transaction(id(GROCERY), "duplicate", true).unwrap()),
            Box::new(|s, _| s.unvoid_transaction(id(GROCERY)).unwrap())),
        ("unvoid_many",
            Box::new(|s, _| s.void_transaction(id(GROCERY), "duplicate", true).unwrap()),
            Box::new(|s, _| { s.unvoid_many(&[id(GROCERY)]).unwrap(); })),
        ("void_duplicate",
            Box::new(|_, f| add_card_payment_pair(f)),
            Box::new(|s, _| {
                s.reload_if_stale().unwrap();
                let pairs = s.detect_duplicates(2026).unwrap();
                let pair = pairs.iter().find(|p| p.blocker.is_none()).expect("a voidable duplicate pair");
                s.void_duplicate(pair).unwrap();
            })),
        ("void_duplicates",
            Box::new(|_, f| add_card_payment_pair(f)),
            Box::new(|s, _| {
                s.reload_if_stale().unwrap();
                let pairs: Vec<_> = s.detect_duplicates(2026).unwrap().into_iter().filter(|p| p.blocker.is_none()).collect();
                assert_eq!(s.void_duplicates(&pairs).unwrap(), pairs.len());
            })),
        ("migrate_void_markers",
            Box::new(|_, f| {
                // A legacy void: commented out by hand, no marker line.
                let mut t = fs::read_to_string(f.data().join("simple.journal")).unwrap();
                t.push_str("\n; 2026-03-20 * Old void\n;     ; glean-id: 10000000-0000-4000-8000-000000000009\n;     expenses:misc  $1.00\n;     assets:checking:chase  -$1.00\n");
                fs::write(f.data().join("simple.journal"), t).unwrap();
            }),
            Box::new(|s, _| { s.reload_if_stale().unwrap(); assert!(s.migrate_void_markers(false).unwrap().marked > 0); })),
        ("link_transfer", none(), Box::new(|s, _| s.link_transfer(id(PAYROLL), id(TITHE)).unwrap())),
        ("link_reimbursement", none(), Box::new(|s, _| s.link_reimbursement(id(PAYROLL), id(GROCERY)).unwrap())),
        ("declare_account", none(), Box::new(|s, _| s.declare_account("expenses:pets").unwrap())),
        ("update_config", none(), Box::new(|s, _| {
            s.update_config(&ConfigPatch { tithing_rate: Some(dec!(0.12)), ..Default::default() }).unwrap()
        })),
        ("add_categorization_rule", none(), Box::new(|s, _| {
            s.add_categorization_rule("CORNER GROCERY", "expenses:food:groceries", None).unwrap()
        })),
        ("set_categorization_rule",
            Box::new(|s, _| s.add_categorization_rule("CORNER GROCERY", "expenses:food:groceries", None).unwrap()),
            Box::new(|s, _| {
                let old = s.get_config().rules[0].clone();
                let new = CategorizationRule { account: "expenses:household".into(), ..old.clone() };
                s.set_categorization_rule(Some(&old), new).unwrap();
            })),
        ("remove_categorization_rule",
            Box::new(|s, _| s.add_categorization_rule("CORNER GROCERY", "expenses:food:groceries", None).unwrap()),
            Box::new(|s, _| {
                let old = s.get_config().rules[0].clone();
                s.remove_categorization_rule(&old).unwrap();
            })),
        ("set_envelope_allocation", none(), Box::new(|s, _| {
            s.set_envelope_allocation(2026, 3, "Groceries", "450.00").unwrap()
        })),
        ("move_envelope_allocation", none(), Box::new(|s, _| {
            s.move_envelope_allocation(2026, 3, "Groceries", "Dining", "50.00").unwrap()
        })),
        ("copy_allocations_from_prior_month",
            Box::new(|s, _| s.set_envelope_allocation(2026, 3, "Groceries", "450.00").unwrap()),
            Box::new(|s, _| s.copy_allocations_from_prior_month(2026, 4).unwrap())),
        ("add_recurrence", none(), Box::new(|s, _| s.add_recurrence(recurrence("Netflix")).unwrap())),
        ("update_recurrence",
            Box::new(|s, _| s.add_recurrence(recurrence("Netflix")).unwrap()),
            Box::new(|s, _| {
                let mut r = recurrence("Netflix");
                r.amount = "17.00".into(); // made-up amount
                s.update_recurrence("Netflix", r).unwrap()
            })),
        ("delete_recurrence",
            Box::new(|s, _| s.add_recurrence(recurrence("Netflix")).unwrap()),
            Box::new(|s, _| s.delete_recurrence("Netflix").unwrap())),
        ("materialize_recurrence",
            Box::new(|s, _| s.add_recurrence(recurrence("Netflix")).unwrap()),
            Box::new(|s, _| {
                s.materialize_recurrence("Netflix", NaiveDate::from_ymd_opt(2026, 4, 3).unwrap()).unwrap();
            })),
        ("reconcile_account", none(), Box::new(|s, _| {
            s.reconcile_account("assets:checking:example-bank", NaiveDate::from_ymd_opt(2026, 3, 31).unwrap(), dec!(3200.00)).unwrap();
        })),
        ("import_commit", none(), Box::new(|s, f| {
            let p = s.import_preview(&f.inbox("chase_checking.csv")).unwrap();
            s.import_commit(&p).unwrap();
        })),
        ("import_commit_with_overrides", none(), Box::new(|s, f| {
            let p = s.import_preview(&f.inbox("chase_checking.csv")).unwrap();
            s.import_commit_with_overrides(&p, &[]).unwrap();
        })),
        ("import_commit_many", none(), Box::new(|s, f| {
            let p = s.import_preview(&f.inbox("chase_checking.csv")).unwrap();
            let r = s.import_commit_many(&[p]).unwrap();
            assert!(r.iter().all(|x| x.error.is_none()));
        })),
        ("undo_import_batch",
            Box::new(|s, f| {
                let p = s.import_preview(&f.inbox("chase_checking.csv")).unwrap();
                s.import_commit(&p).unwrap();
            }),
            Box::new(|s, _| {
                let b = s.list_recent_import_batches(1).unwrap().remove(0);
                s.undo_import_batch(&b.batch_id).unwrap();
            })),
        ("import_amazon_orders", none(), Box::new(|s, f| {
            assert!(s.import_amazon_orders(&f.inbox("amazon_orders.csv")).unwrap() > 0);
        })),
        ("save_custom_parser", none(), Box::new(|s, _| {
            let parser: glean_core::models::config::CustomParserConfig = toml::from_str(
                r#"
                slug = "local-cu"
                display_name = "Local CU"
                filename_pattern = "localcu*.csv"
                account = "assets:checking:local-cu"
                date_column = "Date"
                date_format = "%m/%d/%Y"
                payee_column = "Description"
                amount_column = "Amount"
                sign_convention = "bank_positive_inflow"
                "#,
            ).unwrap();
            s.save_custom_parser(parser).unwrap()
        })),
        ("resolve_conflict keep original",
            Box::new(|_, f| { fs::write(conflict_path(f), "; their version\n").unwrap(); }),
            Box::new(|s, f| { s.reload_if_stale().unwrap(); s.resolve_conflict(&conflict_path(f), false).unwrap(); })),
        ("refile",
            Box::new(|_, f| {
                fs::create_dir_all(f.data().join("2026")).unwrap();
                fs::write(f.data().join("2026/03-march.journal"),
                    "2026-04-02 ! APRIL ROW IN MARCH\n    ; glean-id: 00000000-0000-4000-a000-0000000000f1\n    expenses:food:groceries  $7.00\n    assets:checking:chase\n").unwrap();
            }),
            Box::new(|s, _| { s.reload_if_stale().unwrap(); s.refile().unwrap(); })),
        ("resolve_conflict keep conflict",
            Box::new(|_, f| { fs::write(conflict_path(f), "; their version\n").unwrap(); }),
            Box::new(|s, f| { s.reload_if_stale().unwrap(); s.resolve_conflict(&conflict_path(f), true).unwrap(); })),
    ]
}

#[test]
fn every_mutator_undoes_and_redoes_byte_for_byte() {
    for (name, setup, mutate) in every_mutator() {
        let f = Fixture::new();
        let mut store = f.store();
        setup(&mut store, &f);
        let before = f.snapshot();
        let entries_before = store.undo_history(usize::MAX).unwrap().len();

        mutate(&mut store, &f);
        let after = f.snapshot();
        assert_ne!(before, after, "{name}: the mutation changed nothing on disk");
        assert_eq!(
            store.undo_history(usize::MAX).unwrap().len(),
            entries_before + 1,
            "{name}: exactly one undo entry per operation"
        );
        let desc = store.undo_status().unwrap().undo.unwrap().description;
        assert!(!desc.is_empty(), "{name}: the entry says what it was");

        let undone = store.undo(None).unwrap();
        assert_eq!(undone.description, desc);
        assert_same(&before, &f.snapshot(), &format!("{name}: undo"));

        store.redo(None).unwrap();
        assert_same(&after, &f.snapshot(), &format!("{name}: redo"));

        // A fresh store (a restart) still sees the history.
        let mut reopened = f.store();
        reopened.undo(None).unwrap();
        assert_same(&before, &f.snapshot(), &format!("{name}: undo after restart"));
    }
}

/// xorshift64* — deterministic, no dependency.
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn pick(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

#[test]
fn a_random_sequence_undoes_to_the_start_and_redoes_to_the_end() {
    for seed in [1u64, 7, 42, 1234, 99991, 2026] {
        let f = Fixture::new();
        let mut store = f.store();
        let start = f.snapshot();
        let mut rng = Rng(seed);
        let ids = [PAYROLL, GROCERY, K401, TITHE];
        let accounts = ["expenses:travel", "expenses:food:dining", "expenses:food:groceries", "expenses:household"];
        let tags = ["trip:sample-2026", "kid:robin", "biz:yes"];
        let mut applied = 0;
        for step in 0..25 {
            let tx = id(ids[rng.pick(ids.len())]);
            let acct = accounts[rng.pick(accounts.len())];
            let tag = tags[rng.pick(tags.len())].to_string();
            // Failures are allowed (voiding an already-voided id, say); what is
            // not allowed is a failure that changed a file without recording.
            let snap = f.snapshot();
            let n = store.undo_history(usize::MAX).unwrap().len();
            let result = match rng.pick(12) {
                0 => store.mark_reviewed(tx).map(|_| ()),
                1 => store.recategorize_many(&[tx], acct).map(|_| ()),
                2 => store.add_tags_many(&[tx], &[tag]).map(|_| ()),
                3 => store.remove_tags(&[tx], &[tag]).map(|_| ()),
                4 => store.set_notes(tx, &format!("note {step}")),
                5 => store.void_transaction(tx, "dup", true),
                6 => store.unvoid_transaction(tx),
                7 => store.add_transaction(
                    NaiveDate::from_ymd_opt(2026, 3 + rng.pick(3) as u32, 1 + rng.pick(27) as u32).unwrap(),
                    &format!("Payee {step}"), dec!(9.99), "assets:checking:chase", acct, None, // made-up amount
                ).map(|_| ()),
                8 => store.set_envelope_allocation(2026, 3, "Groceries", &format!("{}.00", 100 + step)),
                9 => store.add_categorization_rule(&format!("P{step}"), acct, None),
                10 => store.declare_account(&format!("expenses:misc:{step}")),
                _ => {
                    // Interleave undo/redo with mutations.
                    if rng.pick(2) == 0 { store.undo(None).map(|_| ()) } else { store.redo(None).map(|_| ()) }
                }
            };
            if result.is_ok() {
                applied += 1;
            } else if store.undo_history(usize::MAX).unwrap().len() == n {
                assert_same(&snap, &f.snapshot(), &format!("seed {seed} step {step}: a failure changed files"));
            }
        }
        assert!(applied > 5, "seed {seed}: the sequence did something");
        // End on a mutation, so the redo side is empty and "the final state"
        // is unambiguous.
        store.declare_account("expenses:final").unwrap();
        let end = f.snapshot();

        while store.undo(None).is_ok() {}
        assert_same(&start, &f.snapshot(), &format!("seed {seed}: undo-all"));
        while store.redo(None).is_ok() {}
        assert_same(&end, &f.snapshot(), &format!("seed {seed}: redo-all"));
    }
}

#[test]
fn redo_all_reproduces_the_final_state_when_the_run_ends_on_a_mutation() {
    let f = Fixture::new();
    let mut store = f.store();
    let start = f.snapshot();
    store.mark_reviewed(id(GROCERY)).unwrap();
    store.add_tags_many(&[id(TITHE)], &["trip:sample-2026".into()]).unwrap();
    store.update_config(&ConfigPatch { tithing_rate: Some(dec!(0.2)), ..Default::default() }).unwrap();
    store.void_transaction(id(PAYROLL), "dup", true).unwrap();
    let end = f.snapshot();
    let mut n = 0;
    while store.undo(None).is_ok() { n += 1; }
    assert_eq!(n, 4);
    assert_same(&start, &f.snapshot(), "undo-all");
    assert_eq!(store.get_config().tithing.rate, dec!(0.10), "config re-read after undo");
    while store.redo(None).is_ok() {}
    assert_same(&end, &f.snapshot(), "redo-all");
    assert_eq!(store.get_config().tithing.rate, dec!(0.2));
}

#[test]
fn a_new_change_clears_redo() {
    let f = Fixture::new();
    let mut store = f.store();
    store.mark_reviewed(id(GROCERY)).unwrap();
    store.undo(None).unwrap();
    assert!(store.undo_status().unwrap().redo.is_some());
    store.set_notes(id(TITHE), "x").unwrap();
    assert!(store.undo_status().unwrap().redo.is_none());
    assert!(store.redo(None).is_err());
}

#[test]
fn a_composite_operation_is_one_entry_and_does_not_deadlock() {
    let f = Fixture::new();
    let mut store = f.store();
    store
        .recategorize_and_review(id(GROCERY), "expenses:food:groceries", "expenses:travel")
        .unwrap();
    let h = store.undo_history(10).unwrap();
    assert_eq!(h.len(), 1);
    assert!(h[0].description.contains("Corner Grocery") && h[0].description.contains("expenses:travel"), "{}", h[0].description);
}

#[test]
fn a_noop_records_nothing() {
    let f = Fixture::new();
    let mut store = f.store();
    store.add_categorization_rule("CORNER GROCERY", "expenses:food:groceries", None).unwrap();
    store.add_categorization_rule("CORNER GROCERY", "expenses:food:groceries", None).unwrap();
    assert_eq!(store.undo_history(10).unwrap().len(), 1);
}

#[test]
fn an_outside_edit_refuses_the_undo_and_writes_nothing() {
    let f = Fixture::new();
    let mut store = f.store();
    store.mark_reviewed(id(GROCERY)).unwrap();
    let journal = f.data().join("simple.journal");
    let mut text = fs::read_to_string(&journal).unwrap();
    text.push_str("\n; edited by hand\n");
    fs::write(&journal, &text).unwrap();
    let err = store.undo(None).unwrap_err().to_string();
    assert!(err.contains("simple.journal") && err.contains("outside glean"), "{err}");
    assert_eq!(fs::read_to_string(&journal).unwrap(), text, "the hand edit survives");
    assert!(store.undo_status().unwrap().undo.is_some(), "the entry is still there");
}

#[test]
fn an_expected_id_that_is_not_on_top_is_refused() {
    let f = Fixture::new();
    let mut store = f.store();
    store.mark_reviewed(id(GROCERY)).unwrap();
    let mine = store.undo_status().unwrap().undo.unwrap().id;
    store.set_notes(id(TITHE), "someone else").unwrap();
    let before = f.snapshot();
    let err = store.undo(Some(&mine)).unwrap_err().to_string();
    assert!(err.contains("later change"), "{err}");
    assert_same(&before, &f.snapshot(), "nothing written");
}

#[test]
fn another_store_on_the_same_dir_sees_the_undo_on_refresh() {
    let f = Fixture::new();
    let mut gui = f.store();
    let mut cli = f.store();
    gui.mark_reviewed(id(GROCERY)).unwrap();
    assert!(cli.reload_if_stale().unwrap());
    // The CLI undoes what the GUI did; the GUI sees it the next time it asks.
    let info = cli.undo(None).unwrap();
    assert!(info.description.contains("Corner Grocery"));
    assert!(gui.is_stale().unwrap());
    assert!(gui.reload_if_stale().unwrap());
    assert!(gui.undo_status().unwrap().undo.is_none());
    assert_eq!(gui.undo_status().unwrap().redo.unwrap().id, info.id);
}

#[test]
fn resolving_a_conflict_archives_the_loser_and_lists_no_conflict() {
    for keep_conflict in [false, true] {
        let f = Fixture::new();
        let conflict = conflict_path(&f);
        fs::write(&conflict, "; their version\n").unwrap();
        let original_text = fs::read_to_string(f.data().join("simple.journal")).unwrap();
        let mut store = f.store();
        assert_eq!(store.conflict_files().len(), 1);
        let archive = store.resolve_conflict(&conflict, keep_conflict).unwrap().unwrap();
        assert!(store.conflict_files().is_empty());
        assert!(archive.starts_with(f.data().join(".glean").join("conflicts")));
        let archived = fs::read_to_string(&archive).unwrap();
        if keep_conflict {
            assert_eq!(archived, original_text, "the replaced original is kept");
        } else {
            assert_eq!(archived, "; their version\n", "the dropped copy is kept");
        }
        // The archive is never read as a journal or as a conflict.
        let reopened = f.store();
        assert!(reopened.conflict_files().is_empty());
        store.undo(None).unwrap();
        assert!(conflict.exists() && !archive.exists());
        assert_eq!(store.conflict_files().len(), 1, "undo brings the conflict back");
    }
}

#[test]
fn the_budget_comes_from_glean_toml() {
    let f = Fixture::new();
    let toml_path = f.data().join("glean.toml");
    let mut toml = fs::read_to_string(&toml_path).unwrap();
    toml.push_str("\n[undo]\nbudget_mb = 0\n");
    fs::write(&toml_path, toml).unwrap();
    let mut store = f.store();
    store.mark_reviewed(id(GROCERY)).unwrap();
    store.set_notes(id(TITHE), "x").unwrap();
    store.set_notes(id(TITHE), "y").unwrap();
    let h = store.undo_history(10).unwrap();
    assert_eq!(h.len(), 1, "a zero budget keeps only the newest entry");
    assert!(h[0].description.contains("note"));
}

#[test]
fn import_entries_carry_their_batch_id() {
    let f = Fixture::new();
    let mut store = f.store();
    let p = store.import_preview(&f.inbox("chase_checking.csv")).unwrap();
    let r = store.import_commit(&p).unwrap();
    let head = store.undo_status().unwrap().undo.unwrap();
    assert_eq!(head.import_batch, r.batch_id);
    assert_eq!(head.description, format!("Imported {} from chase_checking.csv", r.imported_count));
}

#[test]
fn a_kept_conflict_that_does_not_parse_can_still_be_undone_without_loading() {
    let f = Fixture::new();
    let conflict = conflict_path(&f);
    fs::write(&conflict, "NOT A JOURNAL\n").unwrap();
    let before = f.snapshot();
    GleanStore::resolve_conflict_in(&f.data(), &conflict, true).unwrap();
    assert!(GleanStore::from_dir(&f.data()).is_err(), "the kept copy does not parse");
    let h = GleanStore::undo_history_in(&f.data(), 5).unwrap();
    assert_eq!(h[0].description, "Kept the conflict copy of simple.journal");
    GleanStore::undo_in(&f.data(), None).unwrap();
    assert_same(&before, &f.snapshot(), "undo without loading");
    assert!(GleanStore::from_dir(&f.data()).is_ok());
}

#[test]
fn the_last_recorded_id_is_this_stores_own_even_when_another_store_wrote_after_it() {
    let f = Fixture::new();
    let mut gui = f.store();
    let mut cli = f.store();
    gui.mark_reviewed(id(GROCERY)).unwrap();
    let mine = gui.last_recorded_undo_id().unwrap().to_string();
    cli.set_notes(id(TITHE), "from the terminal").unwrap();
    let head = gui.undo_status().unwrap().undo.unwrap().id;
    assert_ne!(mine, head, "the log's head is the CLI's change");
    // The locus Undo, bound to `mine`, is refused rather than undoing the CLI's note.
    assert!(gui.undo(Some(&mine)).is_err());
    // A no-op leaves nothing to bind to.
    gui.add_categorization_rule("CORNER GROCERY", "expenses:food:groceries", None).unwrap();
    gui.add_categorization_rule("CORNER GROCERY", "expenses:food:groceries", None).unwrap();
    assert_eq!(gui.last_recorded_undo_id(), None);
}

// ── statement copies (N-15) and redo of an import ──────────────────────────

/// A second journal folder beside `data/`, sharing its parent — and so the
/// default `../statements/` — as the persona run's five journals did.
fn sibling_journal(f: &Fixture) -> PathBuf {
    let other = f.tmp.path().join("other");
    fs::create_dir_all(&other).unwrap();
    for name in ["simple.journal", "accounts.journal", "glean.toml"] {
        fs::copy(f.data().join(name), other.join(name)).unwrap();
    }
    other
}

fn only_statement(dir: &Path) -> PathBuf {
    let mut files: Vec<PathBuf> = fs::read_dir(dir).unwrap().flatten().map(|e| e.path()).collect();
    assert_eq!(files.len(), 1, "{files:?}");
    files.remove(0)
}

#[test]
fn undoing_an_import_keeps_a_statement_copy_other_journals_share() {
    let f = Fixture::new();
    let shared = f.tmp.path().join("statements");
    let mut mine = f.store();
    let p = mine.import_preview(&f.inbox("chase_checking.csv")).unwrap();
    mine.import_commit(&p).unwrap();
    let copy = only_statement(&shared);
    let bytes = fs::read(&copy).unwrap();

    // Another journal in the same parent imports the same statement: same
    // name, same bytes, nothing new to record — it relies on the copy.
    let other = sibling_journal(&f);
    let mut theirs = GleanStore::from_dir(&other).unwrap();
    let p2 = theirs.import_preview(&f.inbox("chase_checking.csv")).unwrap();
    theirs.import_commit(&p2).unwrap();
    assert_eq!(only_statement(&shared), copy);

    mine.undo(None).unwrap();
    assert_eq!(fs::read(&copy).unwrap(), bytes, "the shared copy outlives this journal's undo");
    mine.redo(None).unwrap();
    assert_eq!(fs::read(&copy).unwrap(), bytes);

    // Undo the other way round too, through the no-load path the CLI uses.
    GleanStore::undo_in(&other, None).unwrap();
    assert_eq!(fs::read(&copy).unwrap(), bytes);
}

#[test]
fn a_shared_copy_that_diverged_or_vanished_never_blocks_undo_or_redo() {
    let f = Fixture::new();
    let shared = f.tmp.path().join("statements");
    let mut store = f.store();
    let p = store.import_preview(&f.inbox("chase_checking.csv")).unwrap();
    store.import_commit(&p).unwrap();
    let copy = only_statement(&shared);
    let original = fs::read(&copy).unwrap();

    // Someone else re-copied a different statement under the same name.
    fs::write(&copy, "another journal's statement\n").unwrap();
    store.undo(None).unwrap();
    assert_eq!(fs::read_to_string(&copy).unwrap(), "another journal's statement\n",
        "undo neither deletes nor overwrites a copy it does not own alone");
    store.redo(None).unwrap();
    assert_eq!(fs::read_to_string(&copy).unwrap(), "another journal's statement\n",
        "redo leaves a present copy alone too");

    // Gone entirely: redo puts this import's copy back.
    store.undo(None).unwrap();
    fs::remove_file(&copy).unwrap();
    store.redo(None).unwrap();
    assert_eq!(fs::read(&copy).unwrap(), original);
}

/// The fixture with `statements_dir = "statements"`: copies live inside the
/// journal folder, where glean owns them outright.
fn inside_fixture() -> Fixture {
    let f = Fixture::new();
    let toml = fs::read_to_string(f.data().join("glean.toml")).unwrap();
    let toml = toml.replacen("\n[import.accounts]", "\n[import]\nstatements_dir = \"statements\"\n\n[import.accounts]", 1);
    fs::write(f.data().join("glean.toml"), toml).unwrap();
    f
}

#[test]
fn undo_removes_a_copy_inside_the_journal_folder_and_its_now_empty_folder() {
    let f = inside_fixture();
    let before = f.snapshot();
    let mut store = f.store();
    let p = store.import_preview(&f.inbox("chase_checking.csv")).unwrap();
    store.import_commit(&p).unwrap();
    let after = f.snapshot();
    let folder = f.data().join("statements");
    let copy = only_statement(&folder);

    store.undo(None).unwrap();
    assert!(!copy.exists());
    assert!(!folder.exists(), "no empty statements/ folder is left behind");
    assert_same(&before, &f.snapshot(), "undo");

    store.redo(None).unwrap();
    assert_same(&after, &f.snapshot(), "redo recreates the folder and the copy");
}

#[test]
fn undo_keeps_the_statements_folder_while_it_still_holds_other_copies() {
    let f = inside_fixture();
    let folder = f.data().join("statements");
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join("20250101-earlier.csv"), "kept\n").unwrap();
    let mut store = f.store();
    let p = store.import_preview(&f.inbox("chase_checking.csv")).unwrap();
    store.import_commit(&p).unwrap();
    store.undo(None).unwrap();
    assert_eq!(fs::read_to_string(folder.join("20250101-earlier.csv")).unwrap(), "kept\n");
}

/// Item 5: undo then redo of an import gives back the import exactly — its
/// transactions, its batch id (findable, and on every row), the statement
/// copy and the sidecar — through both doors: the loaded store the desktop
/// holds, and the no-load path `glean undo` / `glean redo` use.
#[test]
fn redo_after_undoing_an_import_restores_it_exactly_on_every_path() {
    for no_load in [false, true] {
        let f = inside_fixture();
        let mut store = f.store();
        let p = store.import_preview(&f.inbox("chase_checking.csv")).unwrap();
        let r = store.import_commit(&p).unwrap();
        let batch = r.batch_id.clone().unwrap();
        let after = f.snapshot();
        let rows = store.export_transactions(None, None).unwrap().len();

        if no_load {
            GleanStore::undo_in(&f.data(), None).unwrap();
            GleanStore::redo_in(&f.data(), None).unwrap();
            store = f.store();
        } else {
            store.undo(None).unwrap();
            assert!(store.list_recent_import_batches(10).unwrap().iter().all(|b| b.batch_id != batch));
            store.redo(None).unwrap();
        }
        assert_same(&after, &f.snapshot(), &format!("no_load={no_load}: redo"));
        assert_eq!(store.export_transactions(None, None).unwrap().len(), rows,
            "no_load={no_load}: the cache shows the rows again");
        let batches = store.list_recent_import_batches(10).unwrap();
        assert_eq!(batches[0].batch_id, batch, "no_load={no_load}: the batch id is back");
        let tagged = f.snapshot().into_iter()
            .filter(|(k, _)| k.ends_with(".journal"))
            .map(|(_, v)| String::from_utf8(v).unwrap())
            .collect::<String>()
            .matches(&format!("glean-import-batch: {batch}"))
            .count();
        assert_eq!(tagged, r.imported_count, "no_load={no_load}: every row carries the batch id");
        // And it is still the same, undoable import.
        let head = store.undo_status().unwrap().undo.unwrap();
        assert_eq!(head.import_batch.as_deref(), Some(batch.as_str()));
    }
}

#[test]
fn a_refused_undo_says_what_to_do_next() {
    let f = Fixture::new();
    let mut store = f.store();
    store.mark_reviewed(id(GROCERY)).unwrap();
    let journal = f.data().join("simple.journal");
    let mut text = fs::read_to_string(&journal).unwrap();
    text.push_str("\n; a hand edit\n");
    fs::write(&journal, text).unwrap();
    let err = store.undo(None).unwrap_err().to_string();
    for want in ["simple.journal", "Nothing was changed", "git diff", "try again", "glean undo --list"] {
        assert!(err.contains(want), "missing {want:?} in: {err}");
    }
    assert!(!err.contains("Newer changes"), "the refused entry is the newest; never claim otherwise: {err}");
    fs::remove_file(&journal).unwrap();
    let err = store.undo(None).unwrap_err().to_string();
    assert!(err.contains("was deleted") && err.contains("restore simple.journal"), "{err}");
}

// ── an import spanning several months (leftovers item 1) ───────────────────
//
// Every batch used to go to the file of its EARLIEST transaction: a year-long
// statement put 1,355 Feb–Dec transactions in `2025/01-january.journal`. Each
// transaction now lands in its own month's file, the batch is still one undo
// entry, and `undo --batch` still finds every row.

const THREE_MONTHS: &str = "\
Details,Posting Date,Description,Amount,Type,Balance,Check or Slip #
DEBIT,01/05/2025,JANUARY GROCER,-10.00,DEBIT_CARD,990.00,
DEBIT,02/07/2025,FEBRUARY GROCER,-20.00,DEBIT_CARD,970.00,
DEBIT,01/28/2025,LATE JANUARY GROCER,-15.00,DEBIT_CARD,955.00,
DEBIT,03/09/2025,MARCH GROCER,-30.00,DEBIT_CARD,925.00,
";

fn three_month_csv(f: &Fixture) -> PathBuf {
    let p = f.tmp.path().join("inbox").join("Chase1234_Activity.csv");
    fs::write(&p, THREE_MONTHS).unwrap();
    p
}

#[test]
fn a_three_month_import_lands_in_three_month_files() {
    let f = Fixture::new();
    let csv = three_month_csv(&f);
    let mut store = f.store();
    let p = store.import_preview(&csv).unwrap();
    assert_eq!(p.new_transactions.len(), 4);
    let want: Vec<PathBuf> = ["2025/01-january.journal", "2025/02-february.journal", "2025/03-march.journal"]
        .iter().map(|r| f.data().join(r)).collect();
    assert_eq!(p.journal_paths, want, "the preview names every month file, oldest first");

    let r = store.import_commit(&p).unwrap();
    assert_eq!(r.journal_paths, want, "the result names every file written");
    let jan = fs::read_to_string(&want[0]).unwrap();
    let feb = fs::read_to_string(&want[1]).unwrap();
    let mar = fs::read_to_string(&want[2]).unwrap();
    assert!(jan.contains("JANUARY GROCER") && jan.contains("LATE JANUARY GROCER"), "{jan}");
    assert!(!jan.contains("FEBRUARY") && !jan.contains("MARCH"), "{jan}");
    assert!(feb.contains("FEBRUARY GROCER") && !feb.contains("MARCH"), "{feb}");
    assert!(mar.contains("MARCH GROCER"), "{mar}");
    let batch = r.batch_id.clone().unwrap();
    for text in [&jan, &feb, &mar] {
        assert!(text.contains(&format!("glean-import-batch: {batch}")));
    }
    let entry = store.list_recent_import_batches(1).unwrap().remove(0);
    assert_eq!(entry.journal_files, vec![
        "2025/01-january.journal".to_string(),
        "2025/02-february.journal".to_string(),
        "2025/03-march.journal".to_string(),
    ], "the sidecar lists every file, so `undo --batch` finds every row");

    // Re-importing the same statement finds nothing new.
    let again = store.import_preview(&csv).unwrap();
    assert_eq!(again.new_transactions.len(), 0);
    assert!(again.journal_paths.is_empty());
}

#[test]
fn undoing_a_three_month_import_restores_every_file() {
    for no_load in [false, true] {
        let f = Fixture::new();
        let csv = three_month_csv(&f);
        let before = f.snapshot();
        let mut store = f.store();
        let p = store.import_preview(&csv).unwrap();
        store.import_commit(&p).unwrap();
        assert_eq!(store.undo_history(usize::MAX).unwrap().len(), 1, "one entry for the whole import");
        let after = f.snapshot();
        if no_load {
            GleanStore::undo_in(&f.data(), None).unwrap();
        } else {
            store.undo(None).unwrap();
        }
        assert_same(&before, &f.snapshot(), &format!("no_load={no_load}: undo"));
        if no_load {
            GleanStore::redo_in(&f.data(), None).unwrap();
        } else {
            store.redo(None).unwrap();
        }
        assert_same(&after, &f.snapshot(), &format!("no_load={no_load}: redo"));
    }
}

#[test]
fn removing_a_three_month_batch_under_newer_changes_takes_every_row() {
    let f = Fixture::new();
    let csv = three_month_csv(&f);
    let mut store = f.store();
    let p = store.import_preview(&csv).unwrap();
    let r = store.import_commit(&p).unwrap();
    store.set_notes(id(TITHE), "a newer change").unwrap();
    let undone = store.undo_import_batch(r.batch_id.as_deref().unwrap()).unwrap();
    assert_eq!(undone.tx_removed, 4);
    assert_eq!(undone.journal_files_touched.len(), 3);
    for rel in ["2025/01-january.journal", "2025/02-february.journal", "2025/03-march.journal"] {
        let text = fs::read_to_string(f.data().join(rel)).unwrap();
        assert!(!text.contains("GROCER"), "{rel}: {text}");
    }
}

#[test]
fn undo_import_batch_does_not_leave_trailing_blank_line_at_eof() {
    let f = Fixture::new();
    let march = f.data().join("2026/03-march.journal");
    fs::create_dir_all(march.parent().unwrap()).unwrap();
    let initial = "\
2026-03-01 * Existing Cafe
    ; glean-id: 11111111-1111-4111-8111-111111111111
    expenses:food:coffee     $5.00
    assets:checking:chase   -$5.00
";
    fs::write(&march, initial).unwrap();

    let mut store = f.store();
    let p = store.import_preview(&f.inbox("chase_checking.csv")).unwrap();
    let r = store.import_commit(&p).unwrap();
    // Put a newer change on top so undo_import_batch exercises the CST stripper.
    store.set_notes(id(TITHE), "newer note").unwrap();
    store.undo_import_batch(r.batch_id.as_deref().unwrap()).unwrap();

    let after = fs::read_to_string(&march).unwrap();
    assert_eq!(
        after, initial,
        "undo_import_batch must restore clean EOF without an extra trailing blank line"
    );
}

// ── a folder import's statement copies (leftovers item 4) ──────────────────
//
// A folder import is one undo entry naming no single batch, and that is how
// undo used to recognise a statement copy — so undoing one left an emptied
// `statements/` folder behind, and treated a copy in the shared
// `../statements/` as an ordinary file it could delete.

fn folder_previews(store: &GleanStore, f: &Fixture) -> Vec<glean_core::store::ImportPreview> {
    let csv = three_month_csv(f);
    vec![
        store.import_preview(&f.inbox("chase_checking.csv")).unwrap(),
        store.import_preview(&csv).unwrap(),
    ]
}

#[test]
fn undoing_a_folder_import_removes_the_statements_folder_it_created() {
    let f = inside_fixture();
    three_month_csv(&f);
    let before = f.snapshot();
    let mut store = f.store();
    let previews = folder_previews(&store, &f);
    for r in store.import_commit_many(&previews).unwrap() {
        assert!(r.error.is_none(), "{:?}", r.error);
    }
    let folder = f.data().join("statements");
    assert_eq!(fs::read_dir(&folder).unwrap().count(), 2, "two statement copies");
    store.undo(None).unwrap();
    assert!(!folder.exists(), "no empty statements/ folder is left behind");
    assert_same(&before, &f.snapshot(), "undo");
}

#[test]
fn undoing_a_folder_import_keeps_the_shared_statement_copies() {
    let f = Fixture::new();
    three_month_csv(&f);
    let shared = f.tmp.path().join("statements");
    let mut store = f.store();
    let previews = folder_previews(&store, &f);
    for r in store.import_commit_many(&previews).unwrap() {
        assert!(r.error.is_none(), "{:?}", r.error);
    }
    let copies: Vec<PathBuf> = fs::read_dir(&shared).unwrap().flatten().map(|e| e.path()).collect();
    assert_eq!(copies.len(), 2);
    store.undo(None).unwrap();
    for c in &copies {
        assert!(c.exists(), "the shared copy {c:?} outlives the undo, as a single import's does");
    }
}

#[test]
fn undo_never_removes_a_statements_folder_that_was_there_before() {
    let f = inside_fixture();
    let folder = f.data().join("statements");
    fs::create_dir_all(&folder).unwrap();
    let mut store = f.store();
    let p = store.import_preview(&f.inbox("chase_checking.csv")).unwrap();
    store.import_commit(&p).unwrap();
    store.undo(None).unwrap();
    assert!(folder.is_dir(), "the household made this folder; undo leaves it, empty or not");
}
