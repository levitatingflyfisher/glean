use crate::error::{GleanError, Result};
use crate::models::transaction::{Posting, Transaction};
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
/// Returns `{ "YYYY-MM" → Decimal }` — months with zero matching rows are
/// omitted (caller fills with zero as needed).
///
/// Sign convention is preserved as stored: expense postings positive, income
/// postings negative (hledger credit convention). Callers who want positive
/// income dollars negate the result themselves — mirroring Five Numbers.
///
/// If `account_prefixes` is empty, returns an empty map (NOT an error). This
/// is load-bearing for `compute_envelope_status`, which may be asked about an
/// envelope configured with no bound accounts.
///
/// Implementation: one grouped `SELECT` using `substr(date, 1, 7)` as the
/// bucket key. Amounts are fetched as TEXT and summed in Rust via
/// `Decimal::from_str` — never via `CAST AS REAL`, which would silently
/// quantize cents to floats.
pub fn sum_postings_by_prefix_monthly(
    conn: &Connection,
    account_prefixes: &[String],
    date_from: NaiveDate, // inclusive
    date_to: NaiveDate,   // inclusive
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
    let sql = format!(
        "SELECT substr(t.date, 1, 7) AS ym, p.amount
         FROM postings p
         JOIN transactions t ON p.transaction_id = t.id
         WHERE ({like_clause})
           AND t.date >= ?{from_idx}
           AND t.date <= ?{to_idx}"
    );

    let mut stmt = conn.prepare(&sql)?;

    // Collect parameter values as owned strings so they live past the call.
    let mut param_values: Vec<String> = account_prefixes
        .iter()
        .map(|p| format!("{p}%"))
        .collect();
    param_values.push(date_from.format("%Y-%m-%d").to_string());
    param_values.push(date_to.format("%Y-%m-%d").to_string());
    let param_refs: Vec<&dyn rusqlite::ToSql> =
        param_values.iter().map(|s| s as &dyn rusqlite::ToSql).collect();

    let rows: Vec<(String, String)> = stmt
        .query_map(param_refs.as_slice(), |r| Ok((r.get(0)?, r.get(1)?)))?
        .filter_map(|r| r.ok())
        .collect();

    let mut out: HashMap<String, Decimal> = HashMap::new();
    for (ym, amount_str) in rows {
        if let Ok(amt) = Decimal::from_str(&amount_str) {
            *out.entry(ym).or_insert(Decimal::ZERO) += amt;
        }
    }
    Ok(out)
}

/// Sum postings to accounts matching a prefix for a given year-month.
/// Amounts are stored as TEXT and summed in Rust as Decimal.
/// If exclude_non_budgeted is true, skip postings to accounts where is_budgeted=0.
pub fn sum_postings_for_month(
    conn: &Connection,
    account_prefix: &str,
    year: i32,
    month: u32,
    exclude_non_budgeted: bool,
) -> Result<Decimal> {
    let date_from = format!("{year}-{month:02}-01");
    // Use first of next month as exclusive upper bound — handles short months correctly
    let (next_year, next_month) = if month == 12 { (year + 1, 1) } else { (year, month + 1) };
    let date_to = format!("{next_year}-{next_month:02}-01");

    let sql = if exclude_non_budgeted {
        "SELECT p.amount
         FROM postings p
         JOIN transactions t ON p.transaction_id = t.id
         LEFT JOIN accounts a ON p.account = a.name
         WHERE p.account LIKE ?1
           AND t.date >= ?2 AND t.date < ?3
           AND COALESCE(a.is_budgeted, 1) = 1"
    } else {
        "SELECT p.amount
         FROM postings p
         JOIN transactions t ON p.transaction_id = t.id
         WHERE p.account LIKE ?1
           AND t.date >= ?2 AND t.date < ?3"
    };

    let mut stmt = conn.prepare(sql)?;
    let amounts: Vec<String> = stmt
        .query_map(params![format!("{account_prefix}%"), date_from, date_to], |r| r.get(0))?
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
/// We iterate each prefix and accumulate a single Decimal sum. This is
/// O(prefixes) queries, which is fine — envelopes are tiny in practice.
///
/// Each prefix is passed through the existing `sum_postings_for_month`
/// helper so parameterization / LIKE handling stays in one place. The
/// non-budgeted-account filter is intentionally OFF here: envelopes sum
/// whatever the user told us to, regardless of the account's budgeted
/// flag — that's an envelope-level concern, not an account-level one.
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

    let sql = if exclude_non_budgeted {
        "SELECT p.amount
         FROM postings p
         JOIN transactions t ON p.transaction_id = t.id
         LEFT JOIN accounts a ON p.account = a.name
         WHERE p.account LIKE ?1
           AND t.date >= ?2 AND t.date < ?3
           AND COALESCE(a.is_budgeted, 1) = 1"
    } else {
        "SELECT p.amount
         FROM postings p
         JOIN transactions t ON p.transaction_id = t.id
         WHERE p.account LIKE ?1
           AND t.date >= ?2 AND t.date < ?3"
    };

    let mut stmt = conn.prepare(sql)?;
    let amounts: Vec<String> = stmt
        .query_map(params![format!("{account_prefix}%"), date_from, date_to], |r| r.get(0))?
        .filter_map(|r| r.ok())
        .collect();

    Ok(amounts.iter()
        .filter_map(|s| Decimal::from_str(s).ok())
        .sum())
}

/// Sum postings to a specific account prefix for an entire calendar year.
pub fn sum_account_for_year(conn: &Connection, account_prefix: &str, year: i32) -> Result<Decimal> {
    let date_from = format!("{year}-01-01");
    let date_to   = format!("{}-01-01", year + 1);

    let mut stmt = conn.prepare(
        "SELECT p.amount FROM postings p
         JOIN transactions t ON p.transaction_id = t.id
         WHERE p.account LIKE ?1 AND t.date >= ?2 AND t.date < ?3"
    )?;
    let amounts: Vec<String> = stmt
        .query_map(params![format!("{account_prefix}%"), date_from, date_to], |r| r.get(0))?
        .filter_map(|r| r.ok())
        .collect();

    Ok(amounts.iter()
        .filter_map(|s| Decimal::from_str(s).ok())
        .sum())
}

/// Get balance of all trackable assets and liabilities (for Net Worth).
/// Only sums accounts starting with "assets:" or "liabilities:".
/// Income and expense account balances are explicitly excluded.
pub fn net_worth_balances(conn: &Connection) -> Result<Decimal> {
    let mut stmt = conn.prepare(
        "SELECT p.amount
         FROM postings p
         LEFT JOIN accounts a ON p.account = a.name
         WHERE (p.account LIKE 'assets:%' OR p.account LIKE 'liabilities:%')
           AND COALESCE(a.is_trackable, 1) = 1"
    )?;
    let amounts: Vec<String> = stmt
        .query_map([], |r| r.get(0))?
        .filter_map(|r| r.ok())
        .collect();

    Ok(amounts.iter()
        .filter_map(|s| Decimal::from_str(s).ok())
        .sum())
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

    let mut pstmt = conn.prepare(
        "SELECT account, amount, currency FROM postings WHERE transaction_id = ?1 ORDER BY id",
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
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?, row.get::<_, String>(2)?))
            })?
            .filter_map(|r| r.ok())
            .filter_map(|(account, amount_str, currency)| {
                amount_str.parse::<Decimal>().ok().map(|amount| Posting {
                    account, amount, currency, tags: vec![],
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
pub fn spending_by_category(
    conn: &Connection,
    year: i32,
    month: u32,
) -> Result<Vec<(String, Decimal)>> {
    let date_from = format!("{year}-{month:02}-01");
    let (ny, nm) = if month == 12 { (year + 1, 1) } else { (year, month + 1) };
    let date_to = format!("{ny}-{nm:02}-01");

    let mut stmt = conn.prepare(
        "SELECT p.account, p.amount
         FROM postings p
         JOIN transactions t ON p.transaction_id = t.id
         LEFT JOIN accounts a ON p.account = a.name
         WHERE p.account LIKE 'expenses:%'
           AND t.date >= ?1 AND t.date < ?2
           AND COALESCE(a.is_budgeted, 1) = 1",
    )?;

    let rows: Vec<(String, String)> = stmt
        .query_map(params![date_from, date_to], |r| Ok((r.get(0)?, r.get(1)?)))?
        .filter_map(|r| r.ok())
        .collect();

    let mut map: std::collections::HashMap<String, Decimal> = std::collections::HashMap::new();
    for (account, amount_str) in rows {
        if let Ok(amt) = amount_str.parse::<Decimal>() {
            if amt <= Decimal::ZERO { continue; }
            // Group by first two segments: "expenses:food:restaurants" → "expenses:food"
            let category: String = account.splitn(3, ':').take(2).collect::<Vec<_>>().join(":");
            *map.entry(category).or_insert(Decimal::ZERO) += amt;
        }
    }

    let mut categories: Vec<(String, Decimal)> = map.into_iter().collect();
    categories.sort_by(|a, b| b.1.cmp(&a.1));
    Ok(categories)
}

/// Sum expense postings grouped by the first two account segments for an entire year.
pub fn spending_by_year(conn: &Connection, year: i32) -> Result<Vec<(String, Decimal)>> {
    let date_from = format!("{year}-01-01");
    let date_to   = format!("{}-01-01", year + 1);

    let mut stmt = conn.prepare(
        "SELECT p.account, p.amount
         FROM postings p
         JOIN transactions t ON p.transaction_id = t.id
         LEFT JOIN accounts a ON p.account = a.name
         WHERE p.account LIKE 'expenses:%'
           AND t.date >= ?1 AND t.date < ?2
           AND COALESCE(a.is_budgeted, 1) = 1",
    )?;

    let rows: Vec<(String, String)> = stmt
        .query_map(params![date_from, date_to], |r| Ok((r.get(0)?, r.get(1)?)))?
        .filter_map(|r| r.ok())
        .collect();

    let mut map: std::collections::HashMap<String, Decimal> = std::collections::HashMap::new();
    for (account, amount_str) in rows {
        if let Ok(amt) = amount_str.parse::<Decimal>() {
            if amt <= Decimal::ZERO { continue; }
            let category: String = account.splitn(3, ':').take(2).collect::<Vec<_>>().join(":");
            *map.entry(category).or_insert(Decimal::ZERO) += amt;
        }
    }

    let mut categories: Vec<(String, Decimal)> = map.into_iter().collect();
    categories.sort_by(|a, b| b.1.cmp(&a.1));
    Ok(categories)
}

/// Current balance for every account (cumulative sum of all postings).
/// Returns sorted alphabetically by account name.
pub fn account_balance_totals(conn: &Connection) -> Result<Vec<(String, Decimal)>> {
    let mut stmt = conn.prepare(
        "SELECT p.account, p.amount FROM postings p ORDER BY p.account",
    )?;

    let rows: Vec<(String, String)> = stmt
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .filter_map(|r| r.ok())
        .collect();

    let mut map: std::collections::HashMap<String, Decimal> = std::collections::HashMap::new();
    for (account, amount_str) in rows {
        if let Ok(amt) = amount_str.parse::<Decimal>() {
            *map.entry(account).or_insert(Decimal::ZERO) += amt;
        }
    }

    let mut accounts: Vec<(String, Decimal)> = map.into_iter().collect();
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
