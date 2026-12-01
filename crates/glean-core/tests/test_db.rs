use glean_core::db::{cache::sync_journals_to_cache, queries::sum_postings_by_prefix_monthly, schema::initialize_schema};
use chrono::NaiveDate;
use rusqlite::{params, Connection};
use rust_decimal_macros::dec;
use std::path::Path;

fn in_memory_db() -> Connection {
    let conn = Connection::open_in_memory().unwrap();
    initialize_schema(&conn).unwrap();
    conn
}

/// Helper: insert a single-posting row directly into the cache for query tests.
/// Bypasses the full Transaction/Posting insert helpers so each test can set
/// `(date, account, amount)` tuples crisply without building journals.
fn insert_posting_row(conn: &Connection, tx_id: &str, date: &str, account: &str, amount: &str) {
    // Transactions require a journal_file + journal_line; use placeholders.
    conn.execute(
        "INSERT OR IGNORE INTO transactions
         (id,date,payee,reviewed,reviewed_by,transfer_pair,reimburses,
          import_source,import_file,import_line,auto_categorized,notes,
          journal_file,journal_line)
         VALUES (?1,?2,'test-payee',0,NULL,NULL,NULL,
                 NULL,NULL,NULL,0,NULL,'/dev/null',1)",
        params![tx_id, date],
    ).unwrap();
    conn.execute(
        "INSERT INTO postings (transaction_id, account, amount, currency)
         VALUES (?1, ?2, ?3, 'USD')",
        params![tx_id, account, amount],
    ).unwrap();
}

#[test]
fn schema_creates_all_tables() {
    let conn = in_memory_db();
    let tables: Vec<String> = conn
        .prepare("SELECT name FROM sqlite_master WHERE type='table'").unwrap()
        .query_map([], |r| r.get(0)).unwrap()
        .filter_map(|r| r.ok())
        .collect();

    for expected in &["transactions", "postings", "posting_tags", "accounts", "categorization_rules"] {
        assert!(tables.contains(&expected.to_string()), "missing table: {expected}");
    }
}

/// Every lookup the reports make — a transaction's postings, an account's
/// postings, a date range, a posting's tags — must use an index. Without them
/// each per-transaction postings lookup scanned the whole table, so a year of
/// transactions took ~0.5 s instead of ~7 ms on a household ledger.
#[test]
fn schema_indexes_the_lookups_reports_make() {
    let conn = in_memory_db();
    let mut stmt = conn
        .prepare("SELECT name FROM sqlite_master WHERE type = 'index' AND name LIKE 'idx_%'")
        .unwrap();
    let names: Vec<String> = stmt.query_map([], |r| r.get(0)).unwrap().map(|r| r.unwrap()).collect();
    for want in ["idx_postings_tx", "idx_postings_account", "idx_tx_date", "idx_tags_posting"] {
        assert!(names.iter().any(|n| n == want), "missing index {want}; have {names:?}");
    }
    let plan: String = conn
        .query_row("EXPLAIN QUERY PLAN SELECT * FROM postings WHERE transaction_id = 'x'", [], |r| r.get(3))
        .unwrap();
    assert!(plan.contains("idx_postings_tx"), "postings by transaction must use the index: {plan}");
}

#[test]
fn sync_loads_fixture_transactions() {
    let conn = in_memory_db();
    sync_journals_to_cache(
        &conn,
        Path::new("tests/sample"),
        &[Path::new("tests/sample/simple.journal").to_path_buf()],
        &[Path::new("tests/sample/accounts.journal").to_path_buf()],
    ).unwrap();

    let count: i64 = conn
        .query_row("SELECT COUNT(*) FROM transactions", [], |r| r.get(0))
        .unwrap();
    assert_eq!(count, 4);

    let posting_count: i64 = conn
        .query_row("SELECT COUNT(*) FROM postings", [], |r| r.get(0))
        .unwrap();
    assert_eq!(posting_count, 8); // 2 postings per transaction × 4
}

#[test]
fn sync_loads_account_flags() {
    let conn = in_memory_db();
    sync_journals_to_cache(&conn, Path::new("tests/sample"), &[], &[Path::new("tests/sample/accounts.journal").to_path_buf()]).unwrap();

    let is_budgeted: i64 = conn.query_row(
        "SELECT is_budgeted FROM accounts WHERE name = 'assets:retirement:sample-401k'",
        [], |r| r.get(0),
    ).unwrap();
    assert_eq!(is_budgeted, 0); // false → 0
}

// ── sum_postings_by_prefix_monthly ──────────────────────────────────────

/// Prefix matching — any of the supplied prefixes count; different months
/// sum into different buckets; unmatched accounts are ignored.
#[test]
fn sum_postings_by_prefix_monthly_groups_by_month_and_matches_any_prefix() {
    let conn = in_memory_db();
    // Jan groceries + Jan restaurants (both match food prefixes) + a Jan posting
    // that does NOT match (should be ignored).
    insert_posting_row(&conn, "aaaa0000-0000-4000-a000-000000000001",
        "2026-01-05", "expenses:food:groceries", "100.00");
    insert_posting_row(&conn, "aaaa0000-0000-4000-a000-000000000002",
        "2026-01-12", "expenses:food:restaurants", "25.50");
    insert_posting_row(&conn, "aaaa0000-0000-4000-a000-000000000003",
        "2026-01-15", "expenses:rent", "1500.00"); // should NOT match
    // Feb groceries only.
    insert_posting_row(&conn, "aaaa0000-0000-4000-a000-000000000004",
        "2026-02-03", "expenses:food:groceries", "60.00");

    let prefixes = vec![
        "expenses:food:groceries".to_string(),
        "expenses:food:restaurants".to_string(),
    ];
    let got = sum_postings_by_prefix_monthly(
        &conn,
        &prefixes,
        NaiveDate::from_ymd_opt(2026, 1, 1).unwrap(),
        NaiveDate::from_ymd_opt(2026, 2, 28).unwrap(),
    ).unwrap();

    assert_eq!(got.get("2026-01").copied(), Some(dec!(125.50)));
    assert_eq!(got.get("2026-02").copied(), Some(dec!(60.00)));
    // Rent posting must not leak into the food bucket — only two month keys.
    assert_eq!(got.len(), 2, "unexpected keys: {:?}", got.keys().collect::<Vec<_>>());
}

/// A month with no rows in the requested range is omitted from the map —
/// caller is responsible for filling zero.
#[test]
fn sum_postings_by_prefix_monthly_omits_zero_rows() {
    let conn = in_memory_db();
    insert_posting_row(&conn, "bbbb0000-0000-4000-a000-000000000001",
        "2026-03-05", "expenses:food", "40.00");

    let prefixes = vec!["expenses:food".to_string()];
    let got = sum_postings_by_prefix_monthly(
        &conn,
        &prefixes,
        NaiveDate::from_ymd_opt(2026, 1, 1).unwrap(),
        NaiveDate::from_ymd_opt(2026, 3, 31).unwrap(),
    ).unwrap();

    // Jan and Feb had no rows → absent from the map.
    assert!(!got.contains_key("2026-01"));
    assert!(!got.contains_key("2026-02"));
    assert_eq!(got.get("2026-03").copied(), Some(dec!(40.00)));
}

/// Empty prefix slice returns an empty map — not an error.
#[test]
fn sum_postings_by_prefix_monthly_empty_prefixes_returns_empty_map() {
    let conn = in_memory_db();
    insert_posting_row(&conn, "cccc0000-0000-4000-a000-000000000001",
        "2026-03-05", "expenses:food", "40.00");

    let got = sum_postings_by_prefix_monthly(
        &conn,
        &[],
        NaiveDate::from_ymd_opt(2026, 1, 1).unwrap(),
        NaiveDate::from_ymd_opt(2026, 12, 31).unwrap(),
    ).unwrap();

    assert!(got.is_empty());
}

/// The date_to boundary is inclusive: a posting on the exact to-date counts.
#[test]
fn sum_postings_by_prefix_monthly_includes_both_boundaries() {
    let conn = in_memory_db();
    insert_posting_row(&conn, "dddd0000-0000-4000-a000-000000000001",
        "2026-01-01", "expenses:food", "10.00"); // lower boundary
    insert_posting_row(&conn, "dddd0000-0000-4000-a000-000000000002",
        "2026-01-31", "expenses:food", "20.00"); // upper boundary

    let got = sum_postings_by_prefix_monthly(
        &conn,
        &["expenses:food".to_string()],
        NaiveDate::from_ymd_opt(2026, 1, 1).unwrap(),
        NaiveDate::from_ymd_opt(2026, 1, 31).unwrap(),
    ).unwrap();

    assert_eq!(got.get("2026-01").copied(), Some(dec!(30.00)));
}

// ── A-STORE-3: the multi-currency guard was a constant ─────────────────────

/// Helper: like `insert_posting_row`, but lets the test choose the commodity.
fn insert_posting_row_in(
    conn: &Connection,
    tx_id: &str,
    date: &str,
    account: &str,
    amount: &str,
    currency: &str,
) {
    conn.execute(
        "INSERT OR IGNORE INTO transactions
         (id,date,payee,reviewed,reviewed_by,transfer_pair,reimburses,
          import_source,import_file,import_line,auto_categorized,notes,
          journal_file,journal_line)
         VALUES (?1,?2,'test-payee',0,NULL,NULL,NULL,
                 NULL,NULL,NULL,0,NULL,'/dev/null',1)",
        params![tx_id, date],
    ).unwrap();
    conn.execute(
        "INSERT INTO postings (transaction_id, account, amount, currency)
         VALUES (?1, ?2, ?3, ?4)",
        params![tx_id, account, amount, currency],
    ).unwrap();
}

/// `GleanStore::has_mixed_currencies()` was `-> bool { false }`, so the
/// "report does not yet support multi-currency" guard it gates could never
/// fire. Ask the cache instead (report `A:A-STORE-3`).
#[test]
fn a_store_3_has_multiple_currencies_is_false_for_one_commodity() {
    let conn = in_memory_db();
    insert_posting_row_in(&conn, "t1", "2026-01-05", "expenses:food", "50.00", "USD");
    insert_posting_row_in(&conn, "t2", "2026-01-06", "assets:checking", "-50.00", "USD");
    assert!(!glean_core::db::queries::has_multiple_currencies(&conn).unwrap());
}

#[test]
fn a_store_3_has_multiple_currencies_is_true_for_two_commodities() {
    let conn = in_memory_db();
    insert_posting_row_in(&conn, "t1", "2026-01-05", "expenses:food", "50.00", "USD");
    insert_posting_row_in(&conn, "t2", "2026-01-06", "expenses:food", "10.00", "EUR");
    assert!(
        glean_core::db::queries::has_multiple_currencies(&conn).unwrap(),
        "two distinct commodities in the cache must report as mixed"
    );
}

#[test]
fn a_store_3_has_multiple_currencies_is_false_for_an_empty_cache() {
    let conn = in_memory_db();
    assert!(!glean_core::db::queries::has_multiple_currencies(&conn).unwrap());
}

// ── A-DB-2: posting tags never left the cache ──────────────────────────────

/// `sync_journals_to_cache` populates `posting_tags`, but `query_transactions`
/// built every `Posting` with `tags: vec![]` and nothing ever read the table
/// back. So `glean search "kid:emma"` found nothing, and a JSON export used as
/// a backup silently dropped data the journal still held (report `A:A-DB-2`).
///
/// The fixture deliberately mixes a tagged and an untagged posting: reading the
/// `GROUP_CONCAT` column as a non-nullable `String` would make the untagged row
/// error out and get swallowed by the row filter, losing the posting entirely.
#[test]
fn a_db_2_posting_tags_round_trip_through_the_cache() {
    use glean_core::db::queries::get_transactions_for_period;

    let dir = tempfile::tempdir().unwrap();
    let journal = dir.path().join("2026.journal");
    std::fs::write(
        &journal,
        "2026-01-05 * Souvenir Shop\n\
         \x20   ; glean-id: 11111111-1111-4111-8111-111111111111\n\
         \x20   expenses:travel:gifts    $40.00  ; kid:emma, trip:utah\n\
         \x20   assets:checking:chase   -$40.00\n",
    )
    .unwrap();

    let conn = in_memory_db();
    sync_journals_to_cache(&conn, dir.path(), &[journal], &[]).unwrap();

    let txns = get_transactions_for_period(&conn, Some(2026), Some(1)).unwrap();
    assert_eq!(txns.len(), 1);
    let tx = &txns[0];
    assert_eq!(tx.postings.len(), 2, "the untagged posting must survive the join");

    let tagged = tx
        .postings
        .iter()
        .find(|p| p.account == "expenses:travel:gifts")
        .expect("tagged posting present");
    // Sorted before comparing: `GROUP_CONCAT`'s order is unspecified by
    // SQLite. It happens to follow rowid order today, so the tags come back in
    // journal order — but nothing guarantees that across a plan change or a
    // SQLite upgrade, and pinning it would make this test fail for a reason
    // that has nothing to do with the bug it guards. The fix is here, not an
    // `ORDER BY` inside the aggregate: the read-back must not depend on an
    // ordering the query does not promise, and the tag *set* is what every
    // consumer (search, export, review) actually uses.
    let mut tags = tagged.tags.clone();
    tags.sort();
    assert_eq!(
        tags,
        vec!["kid:emma".to_string(), "trip:utah".to_string()],
        "both inline tags must come back out of the cache"
    );

    let untagged = tx
        .postings
        .iter()
        .find(|p| p.account == "assets:checking:chase")
        .expect("untagged posting present");
    assert!(untagged.tags.is_empty(), "a posting with no tags reports none, not an error");

    // This is exactly the predicate `glean search` applies (`search.rs:12`).
    assert!(tx.matches_query("kid:emma"), "search --tag must find the tagged transaction");
    assert!(tx.matches_query("trip:utah"));
}

// ── A-DB-1 ≡ C-07: a duplicate glean-id built a chimera ────────────────────

/// The transaction row went in with `INSERT OR IGNORE` but the postings went in
/// with a plain `INSERT`, so a second transaction carrying an id already in the
/// cache lost its own date, payee and metadata while its postings were bolted
/// onto the first transaction. January reported February's spending, `export`
/// returned 17 transactions where the journal held 18, and which file won was
/// `WalkDir` readdir order — so the answer could change between runs on the
/// same data. A `glean-id` collision is what a bad merge, a restored backup or
/// a copy-pasted block produces (report `A:A-DB-1` ≡ `C:C-07`).
///
/// Per standing decision B1 this is refused, not repaired: glean neither merges
/// the two nor mints a fresh id, because either would guess at which of two
/// contradictory records the user meant.
#[test]
fn a_db_1_a_glean_id_shared_across_two_journals_is_an_error_naming_both() {
    let dir = tempfile::tempdir().unwrap();
    let jan = dir.path().join("january.journal");
    let feb = dir.path().join("february.journal");
    std::fs::write(
        &jan,
        "2026-01-05 * Grocery Run\n\
         \x20   ; glean-id: 31313131-3131-4131-8131-313131313131\n\
         \x20   expenses:food:groceries     $50.00\n\
         \x20   assets:checking:chase      -$50.00\n",
    )
    .unwrap();
    std::fs::write(
        &feb,
        "2026-02-05 * Grocery Run\n\
         \x20   ; glean-id: 31313131-3131-4131-8131-313131313131\n\
         \x20   expenses:food:groceries     $75.00\n\
         \x20   assets:checking:chase      -$75.00\n",
    )
    .unwrap();

    let conn = in_memory_db();
    let err = sync_journals_to_cache(&conn, dir.path(), &[jan.clone(), feb.clone()], &[])
        .expect_err("a duplicate glean-id must not load silently");
    let msg = err.to_string();
    assert!(
        msg.contains("january.journal") && msg.contains("february.journal"),
        "the error must name both journal files; got {msg:?}"
    );
    assert!(
        msg.contains("31313131-3131-4131-8131-313131313131"),
        "the error must name the duplicated id; got {msg:?}"
    );

    // And no chimera was left behind: the second transaction's postings were
    // never bolted onto the first.
    let posting_count: i64 = conn
        .query_row("SELECT COUNT(*) FROM postings", [], |r| r.get(0))
        .unwrap();
    // The load runs in one transaction, so the refused load leaves nothing
    // behind at all: no half-loaded cache and no chimera.
    assert_eq!(posting_count, 0, "the loser's postings must not join the winner");
}

/// Repro B — two transactions in one file sharing an id. glean used to exit 0
/// with empty stderr and quietly report one four-posting transaction.
#[test]
fn a_db_1_a_glean_id_duplicated_within_one_journal_is_an_error() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("2026.journal");
    std::fs::write(
        &path,
        "2026-01-05 * Grocery Run\n\
         \x20   ; glean-id: 32323232-3232-4232-8232-323232323232\n\
         \x20   expenses:food:groceries     $50.00\n\
         \x20   assets:checking:chase      -$50.00\n\
         \n\
         2026-01-19 * Hardware Store\n\
         \x20   ; glean-id: 32323232-3232-4232-8232-323232323232\n\
         \x20   expenses:home:repairs       $30.00\n\
         \x20   assets:checking:chase      -$30.00\n",
    )
    .unwrap();

    let conn = in_memory_db();
    let err = sync_journals_to_cache(&conn, dir.path(), &[path], &[])
        .expect_err("a duplicate glean-id must not load silently");
    let msg = err.to_string();
    assert!(msg.contains("2026.journal"), "got {msg:?}");
    assert!(msg.contains("32323232-3232-4232-8232-323232323232"), "got {msg:?}");

    let posting_count: i64 = conn
        .query_row("SELECT COUNT(*) FROM postings", [], |r| r.get(0))
        .unwrap();
    assert_eq!(posting_count, 0, "no four-posting chimera; the refused load is rolled back whole");
}

/// Two transactions with *no* id at all still load: R4 derives the id from
/// `{file}:{line}`, so they differ.
#[test]
fn a_db_1_two_id_less_transactions_still_load() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("2026.journal");
    std::fs::write(
        &path,
        "2026-01-05 * Grocery Run\n\
         \x20   expenses:food:groceries     $50.00\n\
         \x20   assets:checking:chase      -$50.00\n\
         \n\
         2026-01-19 * Hardware Store\n\
         \x20   expenses:home:repairs       $30.00\n\
         \x20   assets:checking:chase      -$30.00\n",
    )
    .unwrap();

    let conn = in_memory_db();
    sync_journals_to_cache(&conn, dir.path(), &[path], &[]).unwrap();
    let count: i64 = conn
        .query_row("SELECT COUNT(*) FROM transactions", [], |r| r.get(0))
        .unwrap();
    assert_eq!(count, 2);
}

/// The three tests above call `sync_journals_to_cache` directly. This one
/// drives the boundary a user actually hits — `GleanStore::from_dir` on a data
/// directory — so the refusal is pinned as *reachable* from there and not
/// swallowed on the way out.
///
/// It is worth its own test because this fix trades wrong numbers for a store
/// that will not open: a backup copy left inside the data dir used to double
/// every figure and now fails `status`, `export`, `search`, `review`,
/// `categorize`, `import` and both UIs until it is moved out. That is the
/// specified behaviour under standing decision B1, and this is the test that
/// says so at the level the user meets it.
#[test]
fn a_db_1_from_dir_refuses_a_data_dir_holding_a_duplicate_glean_id() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("glean.toml"),
        "[tithing]\n\
         base_accounts = [\"income:salary\"]\n\
         exclude_accounts = []\n\
         rate = 0.10\n\
         \n\
         [sync]\n\
         journal_dir = \".\"\n\
         cache_path = \":memory:\"\n",
    )
    .unwrap();
    std::fs::write(
        dir.path().join("january.journal"),
        "2026-01-05 * Grocery Run\n\
         \x20   ; glean-id: 33333333-3333-4333-8333-333333333333\n\
         \x20   expenses:food:groceries     $50.00\n\
         \x20   assets:checking:chase      -$50.00\n",
    )
    .unwrap();
    std::fs::write(
        dir.path().join("february.journal"),
        "2026-02-05 * Grocery Run\n\
         \x20   ; glean-id: 33333333-3333-4333-8333-333333333333\n\
         \x20   expenses:food:groceries     $75.00\n\
         \x20   assets:checking:chase      -$75.00\n",
    )
    .unwrap();

    let err = glean_core::store::GleanStore::from_dir(dir.path())
        .err()
        .expect("a data dir holding a duplicate glean-id must not open");
    let msg = err.to_string();

    // Assert the duplicate-id error *specifically*. `from_dir` runs
    // find_config -> parse_config_file -> validate_rules before it syncs
    // anything, so a bare `is_err()` would also pass on a fixture whose
    // glean.toml is merely malformed, and would prove nothing about the check
    // this test exists to reach.
    assert!(msg.contains("duplicate glean-id"), "got {msg:?}");
    assert!(msg.contains("33333333-3333-4333-8333-333333333333"), "got {msg:?}");
    // Which file is "incoming" and which is "already used by" depends on
    // WalkDir readdir order, so assert both are named, never their order.
    assert!(
        msg.contains("january.journal") && msg.contains("february.journal"),
        "the error must name both journal files; got {msg:?}"
    );
}

// ── the category breakdowns must be byte-deterministic ─────────────────────

/// Both breakdowns fold their rows into a `HashMap` and then apply a *stable*
/// sort on the total alone, so two categories that spent the same amount came
/// out in `HashMap::into_iter()` order — which Rust deliberately randomises per
/// process. The same journal therefore produced a different breakdown on
/// consecutive runs: bars swapped places in the TUI and the GUI, and diffing
/// two exports of unchanged data was not empty. Equal totals now tie-break on
/// the category name, ascending.
///
/// This test is a *pin*, not a reliable repro: with three tied categories the
/// unfixed code happens to agree with name order about one run in six.
#[test]
fn spending_by_category_breaks_ties_on_the_account_name() {
    let conn = in_memory_db();
    // Inserted in an order that is neither the name order nor its reverse, so a
    // fold that leaks insertion order fails here too.
    insert_posting_row(&conn, "t1", "2026-01-05", "expenses:mmm:one",   "100.00");
    insert_posting_row(&conn, "t2", "2026-01-06", "expenses:zzz:two",   "100.00");
    insert_posting_row(&conn, "t3", "2026-01-07", "expenses:aaa:three", "100.00");
    // A bigger category proves the tie-break is the *second* key: total first.
    insert_posting_row(&conn, "t4", "2026-01-08", "expenses:nnn:four",  "500.00");

    let cats = glean_core::db::queries::spending_by_category(&conn, 2026, 1).unwrap();
    assert_eq!(
        cats,
        vec![
            ("expenses:nnn".to_string(), dec!(500.00)),
            ("expenses:aaa".to_string(), dec!(100.00)),
            ("expenses:mmm".to_string(), dec!(100.00)),
            ("expenses:zzz".to_string(), dec!(100.00)),
        ],
        "descending by total, then ascending by name"
    );
}

/// The same for the yearly breakdown, which carries its own copy of the fold.
#[test]
fn spending_by_year_breaks_ties_on_the_account_name() {
    let conn = in_memory_db();
    insert_posting_row(&conn, "t1", "2026-02-05", "expenses:mmm:one",   "100.00");
    insert_posting_row(&conn, "t2", "2026-07-06", "expenses:zzz:two",   "100.00");
    insert_posting_row(&conn, "t3", "2026-11-07", "expenses:aaa:three", "100.00");
    insert_posting_row(&conn, "t4", "2026-12-08", "expenses:nnn:four",  "500.00");

    let cats = glean_core::db::queries::spending_by_year(&conn, 2026).unwrap();
    assert_eq!(
        cats,
        vec![
            ("expenses:nnn".to_string(), dec!(500.00)),
            ("expenses:aaa".to_string(), dec!(100.00)),
            ("expenses:mmm".to_string(), dec!(100.00)),
            ("expenses:zzz".to_string(), dec!(100.00)),
        ],
        "descending by total, then ascending by name"
    );
}
