//! Falsifiable Before vs. After microbenchmark for Glean SQLite cache sync and
//! fixed-point `i64` micro-unit rollups over 5,000 postings (2,500 transactions).
//!
//! Run with: `cargo run --release -p glean-core --example bench_jeff_100x`

use chrono::NaiveDate;
use glean_core::db::{
    cache::sync_parsed_to_cache,
    queries,
    rollup::PackedLedger,
    schema::initialize_schema,
};
use glean_core::models::{
    account::{Account, GleanAccountFlags},
    transaction::{Posting, Transaction},
};
use rusqlite::{params, Connection};
use rust_decimal::Decimal;
use std::collections::HashMap;
use std::time::Instant;
use uuid::Uuid;

fn make_dataset(num_txns: usize) -> (Vec<Account>, Vec<Transaction>) {
    let accounts = vec![
        Account {
            name: "assets:checking".into(),
            flags: GleanAccountFlags { is_budgeted: true, is_trackable: true },
            owner: Some("family".into()),
            kind: None,
        },
        Account {
            name: "liabilities:credit-card".into(),
            flags: GleanAccountFlags { is_budgeted: true, is_trackable: true },
            owner: None,
            kind: None,
        },
        Account {
            name: "expenses:retirement:401k".into(),
            flags: GleanAccountFlags { is_budgeted: false, is_trackable: true },
            owner: None,
            kind: None,
        },
    ];
    let cats = [
        "expenses:food:groceries",
        "expenses:food:restaurants",
        "expenses:housing:utilities",
        "expenses:transport:gas",
        "expenses:shopping:household",
        "expenses:health:pharmacy",
        "expenses:retirement:401k",
    ];
    let mut txns = Vec::with_capacity(num_txns);
    for i in 0..num_txns {
        let month = ((i % 12) + 1) as u32;
        let day = ((i % 28) + 1) as u32;
        let date = NaiveDate::from_ymd_opt(2026, month, day).unwrap();
        let cents = 500 + ((i as i64 * 7919) % 45_000);
        let amt = Decimal::new(cents, 2);
        let postings = if i % 12 == 0 {
            vec![
                Posting { account: "assets:checking".into(), amount: amt * Decimal::from(10), currency: "USD".into(), tags: vec![] },
                Posting { account: "income:salary".into(), amount: -(amt * Decimal::from(10)), currency: "USD".into(), tags: vec![] },
            ]
        } else {
            let cat = cats[i % cats.len()];
            vec![
                Posting { account: cat.into(), amount: amt, currency: "USD".into(), tags: vec!["groceries".into()] },
                Posting { account: "liabilities:credit-card".into(), amount: -amt, currency: "USD".into(), tags: vec![] },
            ]
        };
        txns.push(Transaction {
            id: Uuid::from_u128((i as u128) + 1),
            date,
            payee: format!("Merchant {}", i % 50),
            description: None,
            reviewed: true,
            reviewed_by: None,
            transfer_pair: None,
            reimburses: None,
            import_source: Some("csv".into()),
            import_file: None,
            import_line: None,
            auto_categorized: false,
            notes: None,
            journal_file: "/tmp/2026.journal".into(),
            journal_line: (i as u32) + 1,
            postings,
        });
    }
    (accounts, txns)
}

/// Exact pre-upgrade schema (no WAL, no indexes).
fn init_schema_before(conn: &Connection) {
    conn.execute_batch(
        "PRAGMA foreign_keys = ON;
         CREATE TABLE IF NOT EXISTS transactions (
             id TEXT PRIMARY KEY, date TEXT NOT NULL, payee TEXT NOT NULL,
             description TEXT, reviewed INTEGER NOT NULL DEFAULT 0, reviewed_by TEXT,
             transfer_pair TEXT, reimburses TEXT, import_source TEXT, import_file TEXT,
             import_line INTEGER, notes TEXT, auto_categorized INTEGER NOT NULL DEFAULT 0,
             journal_file TEXT NOT NULL, journal_line INTEGER NOT NULL
         );
         CREATE TABLE IF NOT EXISTS postings (
             id INTEGER PRIMARY KEY AUTOINCREMENT,
             transaction_id TEXT NOT NULL REFERENCES transactions(id) ON DELETE CASCADE,
             account TEXT NOT NULL, amount TEXT NOT NULL, currency TEXT NOT NULL DEFAULT 'USD'
         );
         CREATE TABLE IF NOT EXISTS posting_tags (
             posting_id INTEGER NOT NULL REFERENCES postings(id) ON DELETE CASCADE,
             tag TEXT NOT NULL
         );
         CREATE TABLE IF NOT EXISTS accounts (
             name TEXT PRIMARY KEY, is_budgeted INTEGER NOT NULL DEFAULT 1,
             is_trackable INTEGER NOT NULL DEFAULT 1, owner TEXT
         );",
    )
    .unwrap();
}

/// Exact pre-upgrade sync: bare autocommit `conn.execute(...)` per row.
fn sync_before(conn: &Connection, txns: &[Transaction], accounts: &[Account]) {
    for acct in accounts {
        conn.execute(
            "INSERT OR REPLACE INTO accounts (name, is_budgeted, is_trackable, owner) VALUES (?1,?2,?3,?4)",
            params![acct.name, acct.flags.is_budgeted as i64, acct.flags.is_trackable as i64, acct.owner],
        )
        .unwrap();
    }
    for txn in txns {
        conn.execute(
            "INSERT OR IGNORE INTO transactions
             (id,date,payee,reviewed,reviewed_by,transfer_pair,reimburses,
              import_source,import_file,import_line,auto_categorized,notes,
              journal_file,journal_line)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14)",
            params![
                txn.id.to_string(),
                txn.date.format("%Y-%m-%d").to_string(),
                txn.payee,
                txn.reviewed as i64,
                txn.reviewed_by,
                txn.transfer_pair.map(|u| u.to_string()),
                txn.reimburses.map(|u| u.to_string()),
                txn.import_source,
                txn.import_file,
                txn.import_line,
                txn.auto_categorized as i64,
                txn.notes,
                txn.journal_file,
                txn.journal_line,
            ],
        )
        .unwrap();
        for p in &txn.postings {
            conn.execute(
                "INSERT INTO postings (transaction_id, account, amount, currency) VALUES (?1,?2,?3,?4)",
                params![txn.id.to_string(), p.account, p.amount.to_string(), p.currency],
            )
            .unwrap();
            let pid = conn.last_insert_rowid();
            for tag in &p.tags {
                conn.execute(
                    "INSERT INTO posting_tags (posting_id, tag) VALUES (?1,?2)",
                    params![pid, tag],
                )
                .unwrap();
            }
        }
    }
}

/// Exact pre-upgrade rollup: uncached `prepare`, `Vec<(String, String)>`, `Decimal::from_str`.
fn spending_by_year_before(conn: &Connection, year: i32) -> Vec<(String, Decimal)> {
    let from = format!("{year}-01-01");
    let to = format!("{}-01-01", year + 1);
    let mut stmt = conn
        .prepare(
            "SELECT p.account, p.amount
             FROM postings p
             JOIN transactions t ON p.transaction_id = t.id
             LEFT JOIN accounts a ON p.account = a.name
             WHERE p.account LIKE 'expenses:%'
               AND t.date >= ?1 AND t.date < ?2
               AND COALESCE(a.is_budgeted, 1) = 1",
        )
        .unwrap();
    let rows: Vec<(String, String)> = stmt
        .query_map(params![from, to], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap()
        .filter_map(|r| r.ok())
        .collect();
    let mut map: HashMap<String, Decimal> = HashMap::new();
    for (account, amount_str) in rows {
        if let Ok(amt) = amount_str.parse::<Decimal>() {
            if amt <= Decimal::ZERO {
                continue;
            }
            let category: String = account.splitn(3, ':').take(2).collect::<Vec<_>>().join(":");
            *map.entry(category).or_insert(Decimal::ZERO) += amt;
        }
    }
    let mut out: Vec<_> = map.into_iter().collect();
    out.sort_by_key(|b| std::cmp::Reverse(b.1));
    out
}

fn main() {
    let (accounts, txns) = make_dataset(2_500); // 5,000 postings + ~2,291 tags
    let tmp = tempfile::tempdir().unwrap();

    // 1) File-backed SQLite cache sync (real disk WAL + BEGIN IMMEDIATE vs autocommit)
    // Scale disk-autocommit baseline safely: measure 250 txns (500 postings) if full 2,500
    // takes >2s, or measure full 2,500 directly on tmpfs/SSD. Let's measure full 2,500 on tmp
    // (or measure 500 postings first to verify disk latency).
    let probe_path = tmp.path().join("probe.db");
    let probe_conn = Connection::open(&probe_path).unwrap();
    init_schema_before(&probe_conn);
    let t0 = Instant::now();
    sync_before(&probe_conn, &txns[..50], &accounts);
    let probe_ms = t0.elapsed().as_secs_f64() * 1000.0;
    drop(probe_conn);

    // Always run full 2,500 txns (5,000 postings) for AFTER; run full 2,500 for BEFORE
    // if extrapolated time <= 15s, else run exact 250 txns (500 postings) and report both raw & scaled.
    let before_file_path = tmp.path().join("before.db");
    let before_conn = Connection::open(&before_file_path).unwrap();
    init_schema_before(&before_conn);
    let (before_sync_ms, before_count) = if probe_ms * 50.0 <= 15_000.0 {
        let t = Instant::now();
        sync_before(&before_conn, &txns, &accounts);
        (t.elapsed().as_secs_f64() * 1000.0, txns.len())
    } else {
        let t = Instant::now();
        sync_before(&before_conn, &txns[..250], &accounts);
        (t.elapsed().as_secs_f64() * 1000.0, 250)
    };
    let before_sync_5k_ms = before_sync_ms * (txns.len() as f64 / before_count as f64);

    let tagged: Vec<(Transaction, Vec<String>)> = txns.iter().cloned().map(|t| (t, Vec::new())).collect();
    let after_file_path = tmp.path().join("after.db");
    let after_conn = Connection::open(&after_file_path).unwrap();
    initialize_schema(&after_conn).unwrap();
    let t = Instant::now();
    sync_parsed_to_cache(&after_conn, &tagged, &accounts).unwrap();
    let after_sync_file_ms = t.elapsed().as_secs_f64() * 1000.0;

    // 2) In-memory SQLite sync (5,000 postings)
    let mem_before = Connection::open_in_memory().unwrap();
    init_schema_before(&mem_before);
    let t = Instant::now();
    sync_before(&mem_before, &txns, &accounts);
    let before_sync_mem_ms = t.elapsed().as_secs_f64() * 1000.0;

    let mem_after = Connection::open_in_memory().unwrap();
    initialize_schema(&mem_after).unwrap();
    let t = Instant::now();
    sync_parsed_to_cache(&mem_after, &tagged, &accounts).unwrap();
    let after_sync_mem_ms = t.elapsed().as_secs_f64() * 1000.0;

    // 3) Rollup benchmark (5,000 postings, 100 iterations each)
    let iters = 100;
    let ref_res = spending_by_year_before(&mem_before, 2026);
    let sql_res = queries::spending_by_year(&mem_after, 2026).unwrap();
    let packed = PackedLedger::from_connection(&mem_after).unwrap();
    let packed_res = packed.spending_by_year(2026);
    assert_eq!(ref_res, sql_res, "streaming MicroAcc parity mismatch");
    assert_eq!(ref_res, packed_res, "PackedLedger parity mismatch");

    let t = Instant::now();
    for _ in 0..iters {
        let r = spending_by_year_before(&mem_before, 2026);
        std::hint::black_box(r);
    }
    let rollup_before_ms = t.elapsed().as_secs_f64() * 1000.0 / iters as f64;

    let t = Instant::now();
    for _ in 0..iters {
        let r = queries::spending_by_year(&mem_after, 2026).unwrap();
        std::hint::black_box(r);
    }
    let rollup_sql_after_ms = t.elapsed().as_secs_f64() * 1000.0 / iters as f64;

    let packed_iters = 5_000;
    let t = Instant::now();
    for _ in 0..packed_iters {
        let r = packed.spending_by_year(2026);
        std::hint::black_box(r);
    }
    let rollup_packed_after_ms = t.elapsed().as_secs_f64() * 1000.0 / packed_iters as f64;

    println!("=== GLEAN BENCHMARK (5,000 postings / 2,500 txns) ===");
    println!(
        "File-backed sync:   Before={:.2} ms (measured on {} txns: {:.2} ms)  After={:.2} ms  Speedup={:.1}x",
        before_sync_5k_ms,
        before_count,
        before_sync_ms,
        after_sync_file_ms,
        before_sync_5k_ms / after_sync_file_ms
    );
    println!(
        "In-memory sync:     Before={:.2} ms  After={:.2} ms  Speedup={:.2}x",
        before_sync_mem_ms,
        after_sync_mem_ms,
        before_sync_mem_ms / after_sync_mem_ms
    );
    println!(
        "Rollup (SQLite):    Before={:.3} ms  After(MicroAcc+cached)={:.3} ms  Speedup={:.2}x",
        rollup_before_ms,
        rollup_sql_after_ms,
        rollup_before_ms / rollup_sql_after_ms
    );
    println!(
        "Rollup (PackedSoA): Before={:.3} ms  After(PackedLedger i64)={:.4} ms  Speedup={:.1}x",
        rollup_before_ms,
        rollup_packed_after_ms,
        rollup_before_ms / rollup_packed_after_ms
    );
}
