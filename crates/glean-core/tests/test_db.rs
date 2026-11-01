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

#[test]
fn sync_loads_fixture_transactions() {
    let conn = in_memory_db();
    sync_journals_to_cache(
        &conn,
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
    sync_journals_to_cache(&conn, &[], &[Path::new("tests/sample/accounts.journal").to_path_buf()]).unwrap();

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
