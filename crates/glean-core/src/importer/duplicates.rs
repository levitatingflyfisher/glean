use crate::{error::Result, models::transaction::Transaction};
use chrono::NaiveDate;
use rust_decimal::Decimal;
use rusqlite::Connection;
use std::collections::HashSet;
use std::str::FromStr;
use uuid::Uuid;

#[derive(Debug, Clone)]
pub struct DuplicateInfo {
    pub candidate_index: usize,
    pub existing_id:     Uuid,
    pub existing_date:   NaiveDate,
    pub existing_payee:  String,
}

/// For each candidate transaction, check whether a matching transaction already
/// exists in the DB (same account, ±1 day, same SIGNED amount in Rust).
///
/// Occurrence-aware (hledger model): the dedup key is `(balance-sheet account,
/// ~date, signed amount)`. Signed — not absolute — so a charge and its equal-size
/// refund/reversal on the same account are never collapsed. For each key we skip
/// only as many candidates as there are
/// existing ledger rows — so `max(0, incoming - existing)` genuine repeats import
/// (two identical $5.50 transit fares the same day both survive), while a true
/// re-import of already-present charges is fully skipped. This is enforced by
/// *consuming* each existing row once: an existing transaction claimed as the
/// "original" of one duplicate cannot also match a second identical candidate.
pub fn find_duplicates(conn: &Connection, candidates: &[Transaction]) -> Result<Vec<DuplicateInfo>> {
    let mut duplicates = Vec::new();
    // Existing ledger rows already claimed as the original of a duplicate, keyed by
    // (existing transaction id, the balance-sheet account it matched on).
    let mut consumed: HashSet<(Uuid, String)> = HashSet::new();

    for (idx, candidate) in candidates.iter().enumerate() {
        for posting in &candidate.postings {
            // Match ONLY on the institution's balance-sheet leg (assets:/liabilities:).
            // The same real transaction always lands on the same asset/liability
            // account, but expense/income categories are SHARED across institutions —
            // matching on them causes false cross-account duplicates once rules
            // categorize charges (e.g. two cards both tagged expenses:food:groceries),
            // not just the `:uncategorized` offset.
            if !(posting.account.starts_with("assets:")
                || posting.account.starts_with("liabilities:"))
            {
                continue;
            }
            if let Some(info) = find_matching_transaction(conn, &candidate.date, &posting.account, posting.amount, &consumed)? {
                consumed.insert((info.0, posting.account.clone()));
                duplicates.push(DuplicateInfo {
                    candidate_index: idx,
                    existing_id:     info.0,
                    existing_date:   info.1,
                    existing_payee:  info.2,
                });
                break;  // one posting match is sufficient
            }
        }
    }

    Ok(duplicates)
}

fn find_matching_transaction(
    conn: &Connection,
    date: &NaiveDate,
    account: &str,
    amount: Decimal,
    consumed: &HashSet<(Uuid, String)>,
) -> Result<Option<(Uuid, NaiveDate, String)>> {
    let date_str = date.format("%Y-%m-%d").to_string();
    // Fetch transactions with a posting on this exact account within ±1 day.
    // Never CAST amounts — fetch as TEXT and compare in Rust.
    //
    // Order by distance from the candidate date so an EXACT-date row is consumed
    // before any ±1-day neighbour. Without this, identical-amount charges on
    // consecutive days (e.g. a $3100 transfer on 09-30/10-01/10-02) let each
    // candidate steal a neighbour's exact match, stranding one as a spurious "new"
    // charge → double-count. (t.date, t.id break ties deterministically.)
    let sql = "
        SELECT t.id, t.date, t.payee, p.amount
        FROM transactions t
        JOIN postings p ON p.transaction_id = t.id
        WHERE p.account = ?1
          AND t.date BETWEEN date(?2, '-1 day') AND date(?2, '+1 day')
        ORDER BY ABS(julianday(t.date) - julianday(?2)), t.date, t.id
    ";

    let mut stmt = conn.prepare(sql)?;
    let rows = stmt.query_map(rusqlite::params![account, date_str], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, String>(2)?,
            row.get::<_, String>(3)?,
        ))
    })?;

    for row in rows {
        let (id_str, row_date_str, payee, amt_str) = row?;
        if let Ok(existing_amount) = Decimal::from_str(&amt_str) {
            // Match the SIGNED amount, not the absolute value: a charge (e.g.
            // liabilities:credit:amex -$50) and its refund (+$50) share account,
            // magnitude, and date but move money in OPPOSITE directions — they are
            // distinct events, never the same transaction re-imported. A true
            // duplicate always carries the same sign on the same account.
            if existing_amount == amount {
                let existing_id = id_str.parse::<Uuid>().unwrap_or_else(|_| Uuid::nil());
                // Skip existing rows already claimed by an earlier identical candidate
                // in this same batch — that is what makes a surplus repeat import.
                if consumed.contains(&(existing_id, account.to_string())) {
                    continue;
                }
                let existing_date = NaiveDate::parse_from_str(&row_date_str, "%Y-%m-%d")
                    .unwrap_or(*date);
                return Ok(Some((existing_id, existing_date, payee)));
            }
        }
    }

    Ok(None)
}
