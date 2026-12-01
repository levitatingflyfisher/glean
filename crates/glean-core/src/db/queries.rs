use crate::db::rollup::MicroAcc;
use crate::error::{GleanError, Result};
use crate::models::transaction::{Posting, Transaction};
use crate::scope::Scope;
use chrono::NaiveDate;
use rust_decimal::Decimal;
use rusqlite::{params, Connection};
use std::collections::HashMap;
use std::str::FromStr;
use uuid::Uuid;

/// Sum of posting amounts, bucketed by "YYYY-MM", restricted to accounts
/// matching any of `account_prefixes` (each a LIKE prefix), over the inclusive
/// `[date_from, date_to]` date range.
///
/// Returns `{ "YYYY-MM" -> Decimal }`; months with zero matching rows are
/// omitted (caller fills with zero as needed).
///
/// Sign convention is preserved as stored: expense postings positive, income
/// postings negative (hledger credit convention). Callers who want positive
/// income dollars negate the result themselves, mirroring Five Numbers.
///
/// If `account_prefixes` is empty, returns an empty map (NOT an error). This
/// is load-bearing for `compute_envelope_status`, which may be asked about an
/// envelope configured with no bound accounts.
///
/// Implementation: one grouped `SELECT` using `substr(date, 1, 7)` as the
/// bucket key. Amounts are streamed from SQLite as borrowed `&str` and summed
/// via fixed-point `i64` micro-units (`MicroAcc`) with exact `Decimal`
/// fallback, never via `CAST AS REAL`.
pub fn sum_postings_by_prefix_monthly(
    conn: &Connection,
    account_prefixes: &[String],
    date_from: NaiveDate, // inclusive
    date_to: NaiveDate,   // inclusive
) -> Result<HashMap<String, Decimal>> {
    sum_postings_by_prefix_monthly_scoped(conn, account_prefixes, date_from, date_to, &Scope::default())
}

/// [`sum_postings_by_prefix_monthly`] over the transactions in `scope` only.
pub fn sum_postings_by_prefix_monthly_scoped(
    conn: &Connection,
    account_prefixes: &[String],
    date_from: NaiveDate, // inclusive
    date_to: NaiveDate,   // inclusive
    scope: &Scope,
) -> Result<HashMap<String, Decimal>> {
    if account_prefixes.is_empty() {
        return Ok(HashMap::new());
    }

    // Build `(p.account LIKE ?1 OR p.account LIKE ?2 OR ...)` dynamically.
    // Prefix params come first; then date_from, date_to at the tail.
    let like_clause = (0..account_prefixes.len())
        .map(|i| format!("p.account LIKE ?{}", i + 1))
        .collect::<Vec<_>>()
        .join(" OR ");
    let from_idx = account_prefixes.len() + 1;
    let to_idx   = account_prefixes.len() + 2;
    let (scope_sql, scope_params) = scope.sql(to_idx + 1);
    let sql = format!(
        "SELECT substr(t.date, 1, 7) AS ym, p.amount
         FROM postings p
         JOIN transactions t ON p.transaction_id = t.id
         WHERE ({like_clause})
           AND t.date >= ?{from_idx}
           AND t.date <= ?{to_idx}{scope_sql}"
    );

    let mut stmt = conn.prepare_cached(&sql)?;

    // Collect parameter values as owned strings so they live past the call.
    let mut param_values: Vec<String> = account_prefixes
        .iter()
        .map(|p| format!("{p}%"))
        .collect();
    param_values.push(date_from.format("%Y-%m-%d").to_string());
    param_values.push(date_to.format("%Y-%m-%d").to_string());
    param_values.extend(scope_params);
    let param_refs: Vec<&dyn rusqlite::ToSql> =
        param_values.iter().map(|s| s as &dyn rusqlite::ToSql).collect();

    let mut buckets: HashMap<String, MicroAcc> = HashMap::new();
    let mut rows = stmt.query(param_refs.as_slice())?;
    while let Some(r) = rows.next()? {
        let Ok(ym) = r.get_ref(0)?.as_str() else { continue };
        let Ok(amt_s) = r.get_ref(1)?.as_str() else { continue };
        if let Some(acc) = buckets.get_mut(ym) {
            acc.add_str(amt_s);
        } else {
            let mut acc = MicroAcc::new();
            if acc.add_str(amt_s) {
                buckets.insert(ym.to_owned(), acc);
            }
        }
    }

    Ok(buckets
        .into_iter()
        .map(|(ym, acc)| (ym, acc.to_decimal()))
        .collect())
}

/// Earliest month (`"YYYY-MM"`) in which any posting matches one of
/// `account_prefixes`, or `None` when no posting does.
///
/// Prefix semantics are exactly `sum_postings_by_prefix_monthly`'s
/// (`p.account LIKE 'prefix%'`), so the month this returns is always a month
/// that helper would report a bucket for. Report `C:C-05` uses it to anchor an
/// envelope's rollover walk to the first month that envelope actually existed.
pub fn earliest_posting_month_by_prefix(
    conn: &Connection,
    account_prefixes: &[String],
) -> Result<Option<String>> {
    if account_prefixes.is_empty() {
        return Ok(None);
    }
    let like_clause = (0..account_prefixes.len())
        .map(|i| format!("p.account LIKE ?{}", i + 1))
        .collect::<Vec<_>>()
        .join(" OR ");
    let sql = format!(
        "SELECT MIN(substr(t.date, 1, 7))
         FROM postings p
         JOIN transactions t ON p.transaction_id = t.id
         WHERE ({like_clause})"
    );
    let mut stmt = conn.prepare(&sql)?;
    let param_values: Vec<String> = account_prefixes
        .iter()
        .map(|p| format!("{p}%"))
        .collect();
    let param_refs: Vec<&dyn rusqlite::ToSql> =
        param_values.iter().map(|s| s as &dyn rusqlite::ToSql).collect();
    // `MIN(...)` with no GROUP BY always yields exactly one row — NULL when
    // nothing matched, which `get::<Option<String>>` reads as `None`.
    let found: Option<String> = stmt.query_row(param_refs.as_slice(), |r| r.get(0))?;
    Ok(found)
}

/// Sum postings to accounts matching a prefix for a given year-month.
/// Amounts are stored as TEXT and summed via fixed-point `i64` micro-units
/// with exact `Decimal` fallback.
/// If exclude_non_budgeted is true, skip postings to accounts where is_budgeted=0.
pub fn sum_postings_for_month(
    conn: &Connection,
    account_prefix: &str,
    year: i32,
    month: u32,
    exclude_non_budgeted: bool,
) -> Result<Decimal> {
    let date_from = format!("{year}-{month:02}-01");
    // Use first of next month as exclusive upper bound: handles short months correctly.
    let (next_year, next_month) = if month == 12 { (year + 1, 1) } else { (year, month + 1) };
    let date_to = format!("{next_year}-{next_month:02}-01");
    sum_postings_between(conn, account_prefix, &date_from, &date_to, exclude_non_budgeted, &Scope::default())
}

/// Sum postings to accounts matching `account_prefix` on transactions dated
/// in `[date_from, date_to_exclusive)` and inside `scope` — the one query
/// behind the month, year and scope-bounded Five Numbers. Either bound may be
/// empty, meaning unbounded on that side.
pub fn sum_postings_between(
    conn: &Connection,
    account_prefix: &str,
    date_from: &str,
    date_to_exclusive: &str,
    exclude_non_budgeted: bool,
    scope: &Scope,
) -> Result<Decimal> {
    let (scope_sql, scope_params) = scope.sql(4);
    let sql = if exclude_non_budgeted {
        format!("SELECT p.amount
         FROM postings p
         JOIN transactions t ON p.transaction_id = t.id
         LEFT JOIN accounts a ON p.account = a.name
         WHERE p.account LIKE ?1
           AND t.date >= ?2 AND t.date < ?3
           AND COALESCE(a.is_budgeted, 1) = 1{scope_sql}")
    } else {
        format!("SELECT p.amount
         FROM postings p
         JOIN transactions t ON p.transaction_id = t.id
         WHERE p.account LIKE ?1
           AND t.date >= ?2 AND t.date < ?3{scope_sql}")
    };
    // An empty bound is the open end: every ISO date sorts after "" and
    // before "9999-99-99".
    let from = if date_from.is_empty() { "" } else { date_from };
    let to = if date_to_exclusive.is_empty() { "9999-99-99" } else { date_to_exclusive };

    let mut values: Vec<String> = vec![format!("{account_prefix}%"), from.to_string(), to.to_string()];
    values.extend(scope_params);
    let refs: Vec<&dyn rusqlite::ToSql> = values.iter().map(|v| v as &dyn rusqlite::ToSql).collect();

    let mut stmt = conn.prepare(&sql)?;
    let amounts: Vec<String> = stmt
        .query_map(refs.as_slice(), |r| r.get(0))?
        .filter_map(|r| r.ok())
        .collect();

    Ok(amounts.iter()
        .filter_map(|s| Decimal::from_str(s).ok())
        .sum())
}

/// Sum expense postings hitting ANY of the given account prefixes within a calendar month.
///
/// Used by envelope budgeting: an envelope may target multiple sub-trees
/// (e.g. `["expenses:food:groceries", "expenses:food:restaurants"]`).
/// We iterate each prefix and accumulate a single Decimal sum.
pub fn sum_expense_postings_for_prefix_set_month(
    conn: &Connection,
    prefixes: &[String],
    year: i32,
    month: u32,
) -> Result<Decimal> {
    let mut total = Decimal::ZERO;
    for prefix in prefixes {
        total += sum_postings_for_month(conn, prefix, year, month, false)?;
    }
    Ok(total)
}

/// Sum postings to accounts matching a prefix for an entire calendar year.
pub fn sum_postings_for_year(
    conn: &Connection,
    account_prefix: &str,
    year: i32,
    exclude_non_budgeted: bool,
) -> Result<Decimal> {
    let date_from = format!("{year}-01-01");
    let date_to   = format!("{}-01-01", year + 1);
    sum_postings_between(conn, account_prefix, &date_from, &date_to, exclude_non_budgeted, &Scope::default())
}

/// Sum postings to a specific account prefix for an entire calendar year.
pub fn sum_account_for_year(conn: &Connection, account_prefix: &str, year: i32) -> Result<Decimal> {
    let date_from = format!("{year}-01-01");
    let date_to   = format!("{}-01-01", year + 1);

    let mut stmt = conn.prepare_cached(
        "SELECT p.amount FROM postings p
         JOIN transactions t ON p.transaction_id = t.id
         WHERE p.account LIKE ?1 AND t.date >= ?2 AND t.date < ?3"
    )?;
    let prefix_like = format!("{account_prefix}%");
    let mut rows = stmt.query(params![prefix_like, date_from, date_to])?;
    let mut acc = MicroAcc::new();
    while let Some(r) = rows.next()? {
        if let Ok(s) = r.get_ref(0)?.as_str() {
            acc.add_str(s);
        }
    }
    Ok(acc.to_decimal())
}

/// Income received per `income` account (the bare account and everything
/// under `income:`) for a calendar year, as positive amounts (postings
/// negated), largest first then by name. Used to say where income landed when
/// none of it reached the tithing base.
pub fn income_by_account_for_year(conn: &Connection, year: i32) -> Result<Vec<(String, Decimal)>> {
    let date_from = format!("{year}-01-01");
    let date_to   = format!("{}-01-01", year + 1);
    let mut stmt = conn.prepare(
        "SELECT p.account, p.amount FROM postings p
         JOIN transactions t ON p.transaction_id = t.id
         WHERE (p.account = 'income' OR p.account LIKE 'income:%')
           AND t.date >= ?1 AND t.date < ?2"
    )?;
    let rows: Vec<(String, String)> = stmt
        .query_map(params![date_from, date_to], |r| Ok((r.get(0)?, r.get(1)?)))?
        .filter_map(|r| r.ok())
        .collect();
    let mut sums: std::collections::BTreeMap<String, Decimal> = std::collections::BTreeMap::new();
    for (account, amount) in rows {
        if let Ok(a) = Decimal::from_str(&amount) {
            *sums.entry(account).or_default() -= a;
        }
    }
    let mut out: Vec<(String, Decimal)> = sums.into_iter().collect();
    out.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    Ok(out)
}

/// Get balance of all trackable assets and liabilities (for Net Worth).
/// Sums the `assets` and `liabilities` trees — the bare account itself and
/// everything under it. Income and expense balances are explicitly excluded.
///
/// Report `A:A-DB-4`: the predicate used to be `LIKE 'assets:%' OR LIKE
/// 'liabilities:%'`, so an account literally named `assets` (the usual shape of
/// an opening-balance entry) matched neither and its whole balance dropped out
/// of one of the Five Numbers. Matching the bare name explicitly — rather than
/// widening the LIKE to `'assets%'` — keeps a look-alike such as `assetsX` out.
///
/// Report `C:C-01`: net worth is a point-in-time figure that glean prints under
/// a `=== YYYY MM ===` header, but the query had no `JOIN transactions` and no
/// date bound at all — so every historical month reported the same all-time
/// number. `date_to_exclusive` is a `YYYY-MM-DD` string; only postings on
/// transactions dated strictly before it are summed, matching hledger's
/// `bal ^assets ^liabilities -e <date> -N` and `reports.rs net_worth_monthly`.
pub fn net_worth_balances(conn: &Connection, date_to_exclusive: &str) -> Result<Decimal> {
    let mut stmt = conn.prepare(
        "SELECT p.amount
         FROM postings p
         JOIN transactions t ON p.transaction_id = t.id
         LEFT JOIN accounts a ON p.account = a.name
         WHERE (p.account = 'assets' OR p.account LIKE 'assets:%'
             OR p.account = 'liabilities' OR p.account LIKE 'liabilities:%')
           AND COALESCE(a.is_trackable, 1) = 1
           AND t.date < ?1"
    )?;
    let amounts: Vec<String> = stmt
        .query_map(params![date_to_exclusive], |r| r.get(0))?
        .filter_map(|r| r.ok())
        .collect();

    Ok(amounts.iter()
        .filter_map(|s| Decimal::from_str(s).ok())
        .sum())
}

/// True when the cache holds postings in more than one commodity.
///
/// Report `A:A-STORE-3`: `GleanStore::has_mixed_currencies()` was
/// `-> bool { false }`, so the "report does not yet support multi-currency"
/// guard it gates was dead code that could never fire. Ask the data.
pub fn has_multiple_currencies(conn: &Connection) -> Result<bool> {
    let distinct: i64 = conn.query_row(
        "SELECT COUNT(DISTINCT currency) FROM postings",
        [],
        |r| r.get(0),
    )?;
    Ok(distinct > 1)
}

/// Return the journal file path for a transaction (for write-back).
pub fn get_journal_file(conn: &Connection, tx_id: Uuid) -> Result<String> {
    conn.query_row(
        "SELECT journal_file FROM transactions WHERE id = ?1",
        rusqlite::params![tx_id.to_string()],
        |row| row.get(0),
    )
    .map_err(|e| match e {
        rusqlite::Error::QueryReturnedNoRows => {
            GleanError::NotFound(format!("Transaction {} not found in SQLite cache", tx_id))
        }
        other => GleanError::DatabaseError(other),
    })
}

/// Shared row-mapper: executes `sql` with the given params and reconstructs Transactions.
fn query_transactions(
    conn: &Connection,
    sql: &str,
    params: &[&dyn rusqlite::ToSql],
) -> Result<Vec<Transaction>> {
    let mut stmt = conn.prepare(sql)?;

    let rows: Vec<_> = stmt
        .query_map(params, |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, Option<String>>(3)?,
                row.get::<_, bool>(4)?,
                row.get::<_, Option<String>>(5)?,
                row.get::<_, Option<String>>(6)?,
                row.get::<_, Option<String>>(7)?,
                row.get::<_, Option<String>>(8)?,
                row.get::<_, Option<String>>(9)?,
                row.get::<_, Option<u32>>(10)?,
                row.get::<_, bool>(11)?,
                row.get::<_, Option<String>>(12)?,
                row.get::<_, String>(13)?,
                row.get::<_, u32>(14)?,
            ))
        })?
        .filter_map(|r| r.ok())
        .collect();

    // Report `A:A-DB-2`: `posting_tags` is populated by `sync_journals_to_cache`
    // and was never read back, so every consumer of this function (export,
    // search, categorize, review, reimbursements) saw `tags: []`.
    //
    // `GROUP_CONCAT` over a group with no tag rows yields NULL, so the column
    // MUST be read as `Option<String>` — reading it as `String` would make the
    // row mapper error on every untagged posting and the `filter_map` below
    // would drop those postings entirely. The separator is the default `,`,
    // matching the journal's own inline-tag separator (`parse_posting_tags`
    // splits on `,`), so a journal-sourced tag can never contain one.
    // The order is explicit (alphabetical): GROUP_CONCAT's natural order
    // followed whichever access path the planner chose, so adding an index
    // reordered tags in exports.
    let mut pstmt = conn.prepare(
        "SELECT p.account, p.amount, p.currency, GROUP_CONCAT(pt.tag, ',' ORDER BY pt.tag)
         FROM postings p
         LEFT JOIN posting_tags pt ON pt.posting_id = p.id
         WHERE p.transaction_id = ?1
         GROUP BY p.id
         ORDER BY p.id",
    )?;

    let mut transactions = Vec::new();
    for (id_str, date_str, payee, description, reviewed, reviewed_by,
         transfer_pair_str, reimburses_str, import_source, import_file, import_line,
         auto_categorized, notes, journal_file, journal_line) in rows
    {
        let id = match id_str.parse::<Uuid>() { Ok(u) => u, Err(_) => continue };
        let date = match NaiveDate::parse_from_str(&date_str, "%Y-%m-%d") { Ok(d) => d, Err(_) => continue };
        let transfer_pair = transfer_pair_str.as_deref().and_then(|s| s.parse::<Uuid>().ok());
        let reimburses = reimburses_str.as_deref().and_then(|s| s.parse::<Uuid>().ok());

        let postings: Vec<Posting> = pstmt
            .query_map(params![id_str], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, Option<String>>(3)?,
                ))
            })?
            .filter_map(|r| r.ok())
            .filter_map(|(account, amount_str, currency, tags_csv)| {
                let tags: Vec<String> = tags_csv
                    .as_deref()
                    .map(|s| {
                        s.split(',')
                            .map(|t| t.trim().to_string())
                            .filter(|t| !t.is_empty())
                            .collect()
                    })
                    .unwrap_or_default();
                amount_str.parse::<Decimal>().ok().map(|amount| Posting {
                    account, amount, currency, tags,
                })
            })
            .collect();

        transactions.push(Transaction {
            id, date, payee, description, reviewed, reviewed_by,
            transfer_pair, reimburses, import_source, import_file, import_line,
            auto_categorized, notes, journal_file, journal_line, postings,
        });
    }
    Ok(transactions)
}

/// Sum expense postings grouped by the first two account segments (e.g. "expenses:food").
/// Excludes postings to accounts where is_budgeted = 0.
/// Returns sorted by amount descending.
///
/// Report `A:A-DB-3` ≡ `C:C-02`: this used to skip every posting with
/// `amt <= 0`, so a refund vanished from the bars while `sum_postings_for_month`
/// — the Expenses headline printed beside them — netted it out. The two figures
/// on one screen disagreed by the refund amount with nothing to explain the gap.
/// Refunds are now netted against their category, and the guard moves to the
/// *resulting* category: one that nets to zero or below is not a spending bar.
/// Dropping the per-posting sign filter is safe because the statement already
/// carries `WHERE p.account LIKE 'expenses:%'`, so no income leg ever reaches
/// the loop — the guard only ever discarded credits to expense accounts.
pub fn spending_by_category(
    conn: &Connection,
    year: i32,
    month: u32,
) -> Result<Vec<(String, Decimal)>> {
    let date_from = format!("{year}-{month:02}-01");
    let (ny, nm) = if month == 12 { (year + 1, 1) } else { (year, month + 1) };
    let date_to = format!("{ny}-{nm:02}-01");
    spending_between(conn, &date_from, &date_to, &Scope::default())
}

/// Sum expense postings grouped by the first two account segments for an entire year.
///
/// Same refund handling as `spending_by_category` — see its note on `A:A-DB-3`.
pub fn spending_by_year(conn: &Connection, year: i32) -> Result<Vec<(String, Decimal)>> {
    let date_from = format!("{year}-01-01");
    let date_to   = format!("{}-01-01", year + 1);
    spending_between(conn, &date_from, &date_to, &Scope::default())
}

/// The body of [`spending_by_category`] / [`spending_by_year`]: budgeted
/// expense postings on transactions dated in `[date_from, date_to_exclusive)`
/// and inside `scope`, netted per two-segment category, categories that net
/// to zero or below dropped, sorted by total descending then name.
pub fn spending_between(
    conn: &Connection,
    date_from: &str,
    date_to_exclusive: &str,
    scope: &Scope,
) -> Result<Vec<(String, Decimal)>> {
    let (scope_sql, scope_params) = scope.sql(3);
    let mut stmt = conn.prepare(&format!(
        "SELECT p.account, p.amount
         FROM postings p
         JOIN transactions t ON p.transaction_id = t.id
         LEFT JOIN accounts a ON p.account = a.name
         WHERE p.account LIKE 'expenses:%'
           AND t.date >= ?1 AND t.date < ?2
           AND COALESCE(a.is_budgeted, 1) = 1{scope_sql}",
    ))?;
    let mut values: Vec<String> = vec![date_from.to_string(), date_to_exclusive.to_string()];
    values.extend(scope_params);
    let refs: Vec<&dyn rusqlite::ToSql> = values.iter().map(|v| v as &dyn rusqlite::ToSql).collect();

    let rows: Vec<(String, String)> = stmt
        .query_map(refs.as_slice(), |r| Ok((r.get(0)?, r.get(1)?)))?
        .filter_map(|r| r.ok())
        .collect();

    let mut map: std::collections::HashMap<String, Decimal> = std::collections::HashMap::new();
    for (account, amount_str) in rows {
        if let Ok(amt) = amount_str.parse::<Decimal>() {
            // Group by first two segments: "expenses:food:restaurants" → "expenses:food"
            let category: String = account.splitn(3, ':').take(2).collect::<Vec<_>>().join(":");
            *map.entry(category).or_insert(Decimal::ZERO) += amt;
        }
    }

    let mut categories: Vec<(String, Decimal)> =
        map.into_iter().filter(|(_, total)| *total > Decimal::ZERO).collect();
    // Descending by total, then *ascending by name* — the tie-break is
    // load-bearing, not cosmetic. The fold above is a `HashMap`, whose
    // iteration order Rust randomises per instance, and `sort_by_key` is
    // stable: on the total alone, two categories that spent the same amount
    // came out in whatever order the map happened to yield, so the same
    // journal produced a different breakdown between runs. (Do not "simplify"
    // this back to `sort_by_key(Reverse(*total))` to satisfy
    // `clippy::unnecessary_sort_by` — that is the shape this replaced.)
    categories.sort_by(|(a_name, a_total), (b_name, b_total)| {
        b_total.cmp(a_total).then_with(|| a_name.cmp(b_name))
    });
    Ok(categories)
}

/// How many transactions `scope` selects, and the first and last of their dates.
pub fn count_transactions_in_scope(
    conn: &Connection,
    scope: &Scope,
) -> Result<(usize, Option<NaiveDate>, Option<NaiveDate>)> {
    let (scope_sql, params) = scope.sql(1);
    let refs: Vec<&dyn rusqlite::ToSql> = params.iter().map(|v| v as &dyn rusqlite::ToSql).collect();
    let (n, first, last): (i64, Option<String>, Option<String>) = conn.query_row(
        &format!("SELECT COUNT(*), MIN(t.date), MAX(t.date) FROM transactions t WHERE 1 = 1{scope_sql}"),
        refs.as_slice(),
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )?;
    let day = |s: Option<String>| s.and_then(|d| NaiveDate::parse_from_str(&d, "%Y-%m-%d").ok());
    Ok((n as usize, day(first), day(last)))
}

/// `(account, amount)` for every flow posting on a transaction in `scope`:
/// budgeted `expenses:*` legs (Five Numbers' expense predicate) and all
/// `income:*` legs (its income predicate). Signs as stored.
pub fn flow_postings_in_scope(conn: &Connection, scope: &Scope) -> Result<Vec<(String, Decimal)>> {
    let (scope_sql, params) = scope.sql(1);
    let refs: Vec<&dyn rusqlite::ToSql> = params.iter().map(|v| v as &dyn rusqlite::ToSql).collect();
    let mut stmt = conn.prepare(&format!(
        "SELECT p.account, p.amount
         FROM postings p
         JOIN transactions t ON p.transaction_id = t.id
         LEFT JOIN accounts a ON p.account = a.name
         WHERE ((p.account LIKE 'expenses:%' AND COALESCE(a.is_budgeted, 1) = 1)
                OR p.account LIKE 'income:%'){scope_sql}"
    ))?;
    let rows: Vec<(String, String)> = stmt
        .query_map(refs.as_slice(), |r| Ok((r.get(0)?, r.get(1)?)))?
        .filter_map(|r| r.ok())
        .collect();
    Ok(rows
        .into_iter()
        .filter_map(|(a, amt)| Decimal::from_str(&amt).ok().map(|d| (a, d)))
        .collect())
}

/// Current balance for every account (cumulative sum of all postings).
/// Returns sorted alphabetically by account name.
pub fn account_balance_totals(conn: &Connection) -> Result<Vec<(String, Decimal)>> {
    let mut stmt = conn.prepare_cached(
        "SELECT p.account, p.amount FROM postings p",
    )?;

    let mut map: HashMap<String, MicroAcc> = HashMap::new();
    let mut rows = stmt.query([])?;
    while let Some(r) = rows.next()? {
        let Ok(account) = r.get_ref(0)?.as_str() else { continue };
        let Ok(amt_s) = r.get_ref(1)?.as_str() else { continue };
        if let Some(acc) = map.get_mut(account) {
            acc.add_str(amt_s);
        } else {
            let mut acc = MicroAcc::new();
            if acc.add_str(amt_s) {
                map.insert(account.to_owned(), acc);
            }
        }
    }

    let mut accounts: Vec<(String, Decimal)> = map
        .into_iter()
        .map(|(acct, acc)| (acct, acc.to_decimal()))
        .collect();
    accounts.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(accounts)
}

/// Fetch all transactions that reimburse the given parent transaction.
/// These are transactions where `reimburses = parent_id`.
pub fn reimbursements_for(conn: &Connection, parent_id: Uuid) -> Result<Vec<Transaction>> {
    let parent_str = parent_id.to_string();
    query_transactions(
        conn,
        "SELECT id, date, payee, description, reviewed, reviewed_by,
                transfer_pair, reimburses, import_source, import_file, import_line,
                auto_categorized, notes, journal_file, journal_line
         FROM transactions
         WHERE reimburses = ?1
         ORDER BY date",
        &[&parent_str],
    )
}

/// Fetch all unreviewed transactions from the cache, with optional year/month filters.
/// Pass `None` for either filter to omit that constraint.
pub fn get_unreviewed_transactions(
    conn: &Connection,
    year: Option<i32>,
    month: Option<u32>,
) -> Result<Vec<Transaction>> {
    let year_str  = year.map(|y| format!("{y}"));
    let month_str = month.map(|m| format!("{m:02}"));
    query_transactions(
        conn,
        "SELECT id, date, payee, description, reviewed, reviewed_by,
                transfer_pair, reimburses, import_source, import_file, import_line,
                auto_categorized, notes, journal_file, journal_line
         FROM transactions
         WHERE reviewed = 0
           AND (?1 IS NULL OR strftime('%Y', date) = ?1)
           AND (?2 IS NULL OR strftime('%m', date) = ?2)
         ORDER BY date",
        &[&year_str, &month_str],
    )
}

/// Fetch all transactions that have ANY posting tagged with the given tag.
/// Uses DISTINCT to avoid duplicates when multiple postings share the tag.
pub fn get_transactions_with_tag(conn: &Connection, tag: &str) -> Result<Vec<Transaction>> {
    query_transactions(
        conn,
        "SELECT DISTINCT t.id, t.date, t.payee, t.description, t.reviewed, t.reviewed_by,
                t.transfer_pair, t.reimburses, t.import_source, t.import_file, t.import_line,
                t.auto_categorized, t.notes, t.journal_file, t.journal_line
         FROM transactions t
         JOIN postings p ON p.transaction_id = t.id
         JOIN posting_tags pt ON pt.posting_id = p.id
         WHERE pt.tag = ?1
         ORDER BY t.date",
        &[&tag],
    )
}

/// Every transaction `scope` selects (all review states), ordered by date —
/// the transaction list behind every CLI read command, in the same order and
/// shape as [`get_transactions_for_period`].
pub fn get_transactions_in_scope(conn: &Connection, scope: &Scope) -> Result<Vec<Transaction>> {
    let (scope_sql, params) = scope.sql(1);
    let refs: Vec<&dyn rusqlite::ToSql> = params.iter().map(|v| v as &dyn rusqlite::ToSql).collect();
    query_transactions(
        conn,
        &format!(
            "SELECT t.id, t.date, t.payee, t.description, t.reviewed, t.reviewed_by,
                    t.transfer_pair, t.reimburses, t.import_source, t.import_file, t.import_line,
                    t.auto_categorized, t.notes, t.journal_file, t.journal_line
             FROM transactions t
             WHERE 1 = 1{scope_sql}
             ORDER BY t.date"
        ),
        &refs,
    )
}

/// Fetch all transactions for a period (all review states), with optional year/month filters.
/// Pass `None` for either filter to omit that constraint.
pub fn get_transactions_for_period(
    conn: &Connection,
    year: Option<i32>,
    month: Option<u32>,
) -> Result<Vec<Transaction>> {
    let year_str  = year.map(|y| format!("{y}"));
    let month_str = month.map(|m| format!("{m:02}"));
    query_transactions(
        conn,
        "SELECT id, date, payee, description, reviewed, reviewed_by,
                transfer_pair, reimburses, import_source, import_file, import_line,
                auto_categorized, notes, journal_file, journal_line
         FROM transactions
         WHERE (?1 IS NULL OR strftime('%Y', date) = ?1)
           AND (?2 IS NULL OR strftime('%m', date) = ?2)
         ORDER BY date",
        &[&year_str, &month_str],
    )
}
