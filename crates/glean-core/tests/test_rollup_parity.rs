use chrono::NaiveDate;
use glean_core::db::{
    cache::sync_parsed_to_cache,
    queries,
    rollup::{parse_micros_i64, MicroAcc, PackedLedger},
    schema::initialize_schema,
};
use glean_core::models::{
    account::{Account, GleanAccountFlags},
    transaction::{Posting, Transaction},
};
use rusqlite::{params, Connection};
use rust_decimal::Decimal;
use std::collections::HashMap;
use std::str::FromStr;
use uuid::Uuid;

fn build_synthetic_fixture(num_txns: usize) -> (Vec<Account>, Vec<Transaction>) {
    let accounts = vec![
        Account {
            name: "assets:checking".into(),
            flags: GleanAccountFlags { is_budgeted: true, is_trackable: true },
            owner: Some("family".into()),
            kind: None,
        },
        Account {
            name: "assets:retirement:401k".into(),
            flags: GleanAccountFlags { is_budgeted: false, is_trackable: true },
            owner: Some("family".into()),
            kind: None,
        },
        Account {
            name: "assets:untracked:house".into(),
            flags: GleanAccountFlags { is_budgeted: false, is_trackable: false },
            owner: None,
            kind: None,
        },
        Account {
            name: "liabilities:credit-card".into(),
            flags: GleanAccountFlags { is_budgeted: true, is_trackable: true },
            owner: None,
            kind: None,
        },
        Account {
            name: "expenses:retirement:contrib".into(),
            flags: GleanAccountFlags { is_budgeted: false, is_trackable: true },
            owner: None,
            kind: None,
        },
    ];

    let expense_cats = [
        "expenses:food:groceries",
        "expenses:food:restaurants",
        "expenses:housing:utilities",
        "expenses:transport:gas",
        "expenses:shopping:household",
        "expenses:retirement:contrib",
    ];

    let mut txns = Vec::with_capacity(num_txns);
    // Deterministic LCG for reproducible property coverage.
    let mut seed: u64 = 0x9E37_79B9_7F4A_7C15;
    let mut next_u64 = || -> u64 {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        seed
    };

    for i in 0..num_txns {
        let month = ((i % 12) + 1) as u32;
        let day = ((i % 28) + 1) as u32;
        let date = NaiveDate::from_ymd_opt(2026, month, day).unwrap();
        let r = next_u64();

        let postings = match i % 10 {
            0 => {
                // Salary income (credit negative, checking positive).
                let cents = 250_000 + (r % 150_000) as i64;
                let amt = Decimal::new(cents, 2);
                vec![
                    Posting { account: "assets:checking".into(), amount: amt, currency: "USD".into(), tags: vec![] },
                    Posting { account: "income:salary".into(), amount: -amt, currency: "USD".into(), tags: vec![] },
                ]
            }
            9 => {
                // Fractional 6-dp share/interest or >6-dp fallback posting.
                let amt = if i % 50 == 9 {
                    Decimal::from_str("12.3456789").unwrap() // exercises >6dp exact Decimal fallback
                } else {
                    Decimal::new((100_000 + (r % 9_000_000)) as i64, 6)
                };
                vec![
                    Posting { account: "assets:retirement:401k".into(), amount: amt, currency: "USD".into(), tags: vec![] },
                    Posting { account: "income:dividends".into(), amount: -amt, currency: "USD".into(), tags: vec![] },
                ]
            }
            8 => {
                // Refund (negative expense): nets against its category.
                let cents = 100 + (r % 5_000) as i64;
                let amt = Decimal::new(cents, 2);
                vec![
                    Posting { account: "expenses:food:groceries".into(), amount: -amt, currency: "USD".into(), tags: vec![] },
                    Posting { account: "liabilities:credit-card".into(), amount: amt, currency: "USD".into(), tags: vec![] },
                ]
            }
            _ => {
                let cat = expense_cats[(r as usize) % expense_cats.len()];
                let cents = 150 + (r % 25_000) as i64;
                let amt = Decimal::new(cents, 2);
                let src = if r & 1 == 0 { "liabilities:credit-card" } else { "assets:checking" };
                vec![
                    Posting { account: cat.into(), amount: amt, currency: "USD".into(), tags: vec!["tag-a".into()] },
                    Posting { account: src.into(), amount: -amt, currency: "USD".into(), tags: vec![] },
                ]
            }
        };

        txns.push(Transaction {
            id: Uuid::from_u128((i as u128) + 1),
            date,
            payee: format!("Payee {}", i % 40),
            description: None,
            reviewed: i % 3 == 0,
            reviewed_by: None,
            transfer_pair: None,
            reimburses: None,
            import_source: Some("bench".into()),
            import_file: None,
            import_line: None,
            auto_categorized: false,
            notes: None,
            journal_file: "/tmp/bench.journal".into(),
            journal_line: (i as u32) + 1,
            postings,
        });
    }
    (accounts, txns)
}

/// Naive reference implementation using `Vec<String>` + `Decimal::from_str`.
fn naive_sum_by_prefix_monthly(
    conn: &Connection,
    prefixes: &[String],
    from: NaiveDate,
    to: NaiveDate,
) -> HashMap<String, Decimal> {
    let like_clause = (0..prefixes.len())
        .map(|i| format!("p.account LIKE ?{}", i + 1))
        .collect::<Vec<_>>()
        .join(" OR ");
    let sql = format!(
        "SELECT substr(t.date, 1, 7), p.amount
         FROM postings p JOIN transactions t ON p.transaction_id = t.id
         WHERE ({like_clause}) AND t.date >= ?{} AND t.date <= ?{}",
        prefixes.len() + 1,
        prefixes.len() + 2
    );
    let mut vals: Vec<String> = prefixes.iter().map(|p| format!("{p}%")).collect();
    vals.push(from.format("%Y-%m-%d").to_string());
    vals.push(to.format("%Y-%m-%d").to_string());
    let refs: Vec<&dyn rusqlite::ToSql> = vals.iter().map(|s| s as &dyn rusqlite::ToSql).collect();
    let mut stmt = conn.prepare(&sql).unwrap();
    let rows: Vec<(String, String)> = stmt
        .query_map(refs.as_slice(), |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap()
        .filter_map(|r| r.ok())
        .collect();
    let mut out = HashMap::new();
    for (ym, s) in rows {
        if let Ok(d) = Decimal::from_str(&s) {
            *out.entry(ym).or_insert(Decimal::ZERO) += d;
        }
    }
    out
}

fn naive_spending_by_year(conn: &Connection, year: i32) -> Vec<(String, Decimal)> {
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
    // A refund nets against its category; a category that nets to zero or
    // below is dropped; ties order by name.
    let mut map: HashMap<String, Decimal> = HashMap::new();
    for (acct, s) in rows {
        if let Ok(d) = Decimal::from_str(&s) {
            let cat = acct.splitn(3, ':').take(2).collect::<Vec<_>>().join(":");
            *map.entry(cat).or_insert(Decimal::ZERO) += d;
        }
    }
    let mut out: Vec<_> = map.into_iter().filter(|(_, d)| *d > Decimal::ZERO).collect();
    out.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    out
}

/// The same journal read with the Spread out basis and nothing tagged, which
/// runs the reports' plain income-statement queries: the ones the packed
/// ledger mirrors.
fn spread() -> glean_core::scope::Scope {
    glean_core::scope::Scope::default().with_basis(glean_core::scope::Basis::Spread)
}

/// Pair each transaction with no transaction-level tags, as the parser would.
fn untagged(txns: &[Transaction]) -> Vec<(Transaction, Vec<String>)> {
    txns.iter().cloned().map(|t| (t, Vec::new())).collect()
}

#[test]
fn micro_parser_and_accumulator_match_decimal_edge_cases() {
    let huge = format!("{}.50", "9".repeat(19)); // i64 overflow -> exact Decimal fallback
    let cases = [
        "0",
        "0.00",
        "-0.00",
        "42",
        "125.50",
        "-9500.00",
        "0.000001",
        "-0.123456",
        "1234567890.123456",
        "12.3456789", // >6dp -> exact Decimal fallback
        huge.as_str(),
        "  +15.50  ", // made-up amount
    ];
    let mut acc = MicroAcc::new();
    let mut expected = Decimal::ZERO;
    for s in cases {
        assert!(acc.add_str(s), "failed to parse {s:?}");
        expected += Decimal::from_str(s.trim()).unwrap();
    }
    assert_eq!(acc.to_decimal(), expected);

    // Invalid inputs return None from fast parser.
    assert_eq!(parse_micros_i64(""), None);
    assert_eq!(parse_micros_i64("abc"), None);
    assert_eq!(parse_micros_i64("1.2.3"), None);
    assert_eq!(parse_micros_i64("1e5"), None);
}

#[test]
fn streaming_and_packed_rollups_match_naive_decimal_bit_exact_on_5000_postings() {
    let (accounts, txns) = build_synthetic_fixture(2500); // 5,000 postings
    let conn = Connection::open_in_memory().unwrap();
    initialize_schema(&conn).unwrap();
    sync_parsed_to_cache(&conn, &untagged(&txns), &accounts).unwrap();

    let packed = PackedLedger::from_connection(&conn).unwrap();
    assert_eq!(packed.len(), 5000);

    let from = NaiveDate::from_ymd_opt(2026, 1, 1).unwrap();
    let to = NaiveDate::from_ymd_opt(2026, 12, 31).unwrap();
    let food_prefixes = vec![
        "expenses:food:groceries".to_string(),
        "expenses:food:restaurants".to_string(),
    ];

    let ref_monthly = naive_sum_by_prefix_monthly(&conn, &food_prefixes, from, to);
    let sql_monthly = queries::sum_postings_by_prefix_monthly(&conn, &food_prefixes, from, to).unwrap();
    let packed_monthly = packed.sum_postings_by_prefix_monthly(&food_prefixes, from, to);
    assert_eq!(sql_monthly, ref_monthly);
    assert_eq!(packed_monthly, ref_monthly);

    // Check scale preservation too (exact string representation).
    for (k, v) in &ref_monthly {
        assert_eq!(sql_monthly[k].to_string(), v.to_string());
        assert_eq!(packed_monthly[k].to_string(), v.to_string());
    }

    // Spending by year (non-budgeted accounts excluded, refunds netted).
    let ref_spend = naive_spending_by_year(&conn, 2026);
    let sql_spend = queries::spending_by_year(&conn, 2026).unwrap();
    let packed_spend = packed.spending_by_year(2026);
    assert_eq!(sql_spend, ref_spend);
    assert_eq!(packed_spend, ref_spend);

    // Monthly spending & sums across every month of 2026.
    for m in 1..=12 {
        assert_eq!(
            queries::spending_by_category(&conn, 2026, m).unwrap(),
            packed.spending_by_category(2026, m)
        );
        assert_eq!(
            queries::sum_postings_for_month(&conn, "expenses:", 2026, m, true).unwrap(),
            packed.sum_postings_for_month("expenses:", 2026, m, true)
        );
        assert_eq!(
            queries::sum_postings_for_month(&conn, "income:", 2026, m, false).unwrap(),
            packed.sum_postings_for_month("income:", 2026, m, false)
        );
    }

    // Annual sums, net worth, and full account balance totals.
    assert_eq!(
        queries::sum_postings_for_year(&conn, "expenses:", 2026, true).unwrap(),
        packed.sum_postings_for_year("expenses:", 2026, true)
    );
    assert_eq!(
        queries::sum_postings_for_year(&conn, "income:", 2026, false).unwrap(),
        packed.sum_postings_for_year("income:", 2026, false)
    );
    for bound in ["2026-01-01", "2026-03-15", "2026-07-01", "2027-01-01", "9999-99-99"] {
        assert_eq!(
            queries::net_worth_balances(&conn, bound).unwrap(),
            packed.net_worth_balances(bound),
            "net worth before {bound}"
        );
    }
    assert_eq!(
        queries::account_balance_totals(&conn).unwrap(),
        packed.account_balance_totals()
    );
    for (account, day) in [("assets", 31), ("assets:checking", 15), ("liabilities", 28), ("expenses:food", 1)] {
        let as_of = NaiveDate::from_ymd_opt(2026, 7, day).unwrap();
        assert_eq!(
            glean_core::reconcile::compute_journal_balance(&conn, account, as_of).unwrap(),
            packed.account_balance_as_of(account, as_of),
            "{account} as of {as_of}"
        );
    }

    // The three monthly reports, through their plain-query path.
    let months: Vec<String> = (1..=12).map(|m| format!("2026-{m:02}")).chain(["2026-3".to_string()]).collect();
    let cfg = glean_core::models::config::SpreadConfig::default();
    for depth in [1, 2, 3] {
        assert_eq!(
            glean_core::analytics::reports::spending_by_category_monthly(&conn, &months, depth, &spread(), &cfg).unwrap(),
            packed.spending_by_category_monthly(&months, depth).unwrap(),
            "spending by category at depth {depth}"
        );
    }
    assert_eq!(
        glean_core::analytics::reports::income_vs_expense_monthly(&conn, &months, &spread(), &cfg).unwrap(),
        packed.income_vs_expense_monthly(&months).unwrap()
    );
    assert_eq!(
        glean_core::analytics::reports::net_worth_monthly(&conn, &months).unwrap(),
        packed.net_worth_monthly(&months).unwrap()
    );
}

#[test]
fn packed_ledger_counts_a_bare_balance_sheet_account_and_bounds_net_worth_by_date() {
    let tx = |n: u128, day: u32, legs: &[(&str, i64)]| Transaction {
        id: Uuid::from_u128(n),
        date: NaiveDate::from_ymd_opt(2026, 1, day).unwrap(),
        payee: "Opening".into(),
        description: None,
        reviewed: true,
        reviewed_by: None,
        transfer_pair: None,
        reimburses: None,
        import_source: None,
        import_file: None,
        import_line: None,
        auto_categorized: false,
        notes: None,
        journal_file: "/tmp/bare.journal".into(),
        journal_line: n as u32,
        postings: legs
            .iter()
            .map(|(a, c)| Posting { account: (*a).into(), amount: Decimal::new(*c, 2), currency: "USD".into(), tags: vec![] })
            .collect(),
    };
    let txns = vec![
        tx(1, 1, &[("assets", 500_000), ("liabilities", -30_000), ("equity:opening", -470_000)]),
        tx(2, 20, &[("assets:checking", 10_000), ("assetsX", -10_000)]),
    ];
    let conn = Connection::open_in_memory().unwrap();
    initialize_schema(&conn).unwrap();
    sync_parsed_to_cache(&conn, &untagged(&txns), &[]).unwrap();
    let packed = PackedLedger::from_connection(&conn).unwrap();
    for bound in ["2026-01-01", "2026-01-02", "2026-01-20", "2026-01-21", "9999-99-99"] {
        assert_eq!(
            queries::net_worth_balances(&conn, bound).unwrap(),
            packed.net_worth_balances(bound),
            "net worth before {bound}"
        );
    }
    assert_eq!(packed.net_worth_balances("2026-01-02"), Decimal::new(470_000, 2));
}

#[test]
fn file_backed_cache_leaves_no_wal_or_shm_sidecars() {
    let dir = tempfile::tempdir().unwrap();
    let db_path = dir.path().join(".glean-cache.db");
    let (accounts, txns) = build_synthetic_fixture(20);
    {
        let conn = Connection::open(&db_path).unwrap();
        initialize_schema(&conn).unwrap();
        sync_parsed_to_cache(&conn, &untagged(&txns), &accounts).unwrap();
    }
    assert!(db_path.exists());
    assert!(!dir.path().join(".glean-cache.db-wal").exists());
    assert!(!dir.path().join(".glean-cache.db-shm").exists());
}

#[test]
fn packed_ledger_matches_sqlite_case_insensitive_account_prefixes() {
    let txns = vec![Transaction {
        id: Uuid::from_u128(999),
        date: NaiveDate::from_ymd_opt(2026, 5, 10).unwrap(),
        payee: "Market".into(),
        description: None,
        reviewed: true,
        reviewed_by: None,
        transfer_pair: None,
        reimburses: None,
        import_source: None,
        import_file: None,
        import_line: None,
        auto_categorized: false,
        notes: None,
        journal_file: "/tmp/case.journal".into(),
        journal_line: 1,
        postings: vec![
            Posting { account: "Expenses:Food:Groceries".into(), amount: Decimal::new(5000, 2), currency: "USD".into(), tags: vec![] }, // made-up amount
            Posting { account: "Assets:Checking".into(), amount: Decimal::new(-5000, 2), currency: "USD".into(), tags: vec![] }, // made-up amount
        ],
    }];
    let conn = Connection::open_in_memory().unwrap();
    initialize_schema(&conn).unwrap();
    sync_parsed_to_cache(&conn, &untagged(&txns), &[]).unwrap();
    let packed = PackedLedger::from_connection(&conn).unwrap();

    assert_eq!(
        queries::spending_by_category(&conn, 2026, 5).unwrap(),
        packed.spending_by_category(2026, 5)
    );
    assert_eq!(
        queries::net_worth_balances(&conn, "9999-99-99").unwrap(),
        packed.net_worth_balances("9999-99-99")
    );
}

#[test]
fn micro_acc_trimmed_fallback_and_i64_overflow_preserve_exact_scale() {
    // Whitespace-trimmed >6dp and >i64 fallback values must match Decimal::from_str(s.trim()).
    let mut acc = MicroAcc::new();
    assert!(acc.add_str("  12.3456789  "));
    assert!(acc.add_str_positive("  0.0000001  "));
    assert!(!acc.add_str_positive("  -0.0000001  "));
    assert_eq!(acc.to_decimal().to_string(), "12.3456790");

    // i64 micro overflow with 2dp inputs must preserve scale 2 (not inflate to 6dp).
    let mut ov2 = MicroAcc::new();
    assert!(ov2.add_str("5000000000000.00"));
    assert!(ov2.add_str("5000000000000.00"));
    assert_eq!(ov2.to_decimal().to_string(), "10000000000000.00");

    // Mixed scale across i64 overflow (0dp + 3dp -> 3dp).
    let mut ov_mix = MicroAcc::new();
    assert!(ov_mix.add_str("5000000000000"));
    assert!(ov_mix.add_str("5000000000000.123"));
    assert_eq!(ov_mix.to_decimal().to_string(), "10000000000000.123");
}

#[test]
fn glean_store_rollup_cache_invalidates_on_mutations() {
    let dir = tempfile::tempdir().unwrap();
    let cfg_path = dir.path().join("glean.toml");
    std::fs::write(
        &cfg_path,
        "[sync]\njournal_dir = \".\"\ncache_path = \":memory:\"\n[tithing]\nbase_accounts = [\"income:salary\"]\nexclude_accounts = []\nrate = 0.10\n",
    )
    .unwrap();
    let mut store = glean_core::store::GleanStore::from_dir(dir.path()).unwrap();

    // Populate empty cache first.
    assert!(store.account_balances().unwrap().is_empty());
    assert_eq!(store.five_numbers(2026, 6).unwrap().total_expenses, Decimal::ZERO);

    // Add a transaction and confirm cached rollup invalidates cleanly.
    let date = NaiveDate::from_ymd_opt(2026, 6, 15).unwrap();
    let tx_id = store
        .add_transaction(
            date,
            "Bakery",
            Decimal::new(1000, 2),
            "assets:checking",
            "expenses:food:bakery",
            None,
        )
        .unwrap();
    assert_eq!(
        store.five_numbers(2026, 6).unwrap().total_expenses,
        Decimal::new(1000, 2)
    );
    assert_eq!(
        store.get_account_balance("assets:checking", date).unwrap(),
        Decimal::new(-1000, 2)
    );

    // Recategorize and confirm cached rollup invalidates again.
    store
        .recategorize_posting(tx_id, "expenses:food:bakery", "expenses:dining:cafe")
        .unwrap();
    let cats = store.category_spending(2026, 6).unwrap();
    assert_eq!(cats, vec![("expenses:dining".to_string(), Decimal::new(1000, 2))]);
}
