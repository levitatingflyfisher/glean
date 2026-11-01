use crate::{
    db::queries::get_journal_file,
    error::Result,
    journal_rewriter::set_transaction_comment,
};
use chrono::NaiveDate;
use rust_decimal::Decimal;
use rusqlite::{params, Connection};
use std::fs;
use uuid::Uuid;

/// A detected transfer pair: two transactions with matching amounts and adjacent dates
/// that have only balance-sheet (assets/liabilities) postings.
#[derive(Debug, Clone)]
pub struct TransferPair {
    pub tx_a_id: Uuid,
    pub tx_a_journal: String,
    pub tx_b_id: Uuid,
    pub tx_b_journal: String,
    pub amount: Decimal,
}

/// Find unlinked transfer pairs for the given year.
///
/// Candidates: transactions where ALL postings are to assets/liabilities (no income/expenses)
/// and `transfer_pair IS NULL`.
/// Pairs: two candidates within ±1 day whose positive-posting sums match.
pub fn detect_transfers(conn: &Connection, year: i32) -> Result<Vec<TransferPair>> {
    let year_str = year.to_string();

    let mut stmt = conn.prepare(
        "SELECT t.id, t.date, t.journal_file
         FROM transactions t
         WHERE strftime('%Y', t.date) = ?1
           AND t.transfer_pair IS NULL
           AND NOT EXISTS (
               SELECT 1 FROM postings p
               WHERE p.transaction_id = t.id
                 AND (p.account LIKE 'income:%' OR p.account LIKE 'expenses:%')
           )
         ORDER BY t.date",
    )?;

    let rows: Vec<(String, String, String)> = stmt
        .query_map(params![year_str], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?))
        })?
        .filter_map(|r| r.ok())
        .collect();

    struct Candidate {
        id: Uuid,
        date: NaiveDate,
        journal_file: String,
        positive_sum: Decimal,
    }

    let mut pstmt = conn.prepare("SELECT amount FROM postings WHERE transaction_id = ?1")?;

    let mut candidates: Vec<Candidate> = Vec::new();
    for (id_str, date_str, journal_file) in rows {
        let id = match id_str.parse::<Uuid>() {
            Ok(u) => u,
            Err(_) => continue,
        };
        let date = match NaiveDate::parse_from_str(&date_str, "%Y-%m-%d") {
            Ok(d) => d,
            Err(_) => continue,
        };

        // Sum of positive postings = the "amount" of this transfer leg
        let amounts: Vec<Decimal> = pstmt
            .query_map(params![id_str], |row| row.get::<_, String>(0))?
            .filter_map(|r| r.ok())
            .filter_map(|s| s.parse::<Decimal>().ok())
            .filter(|d| *d > Decimal::ZERO)
            .collect();
        let positive_sum: Decimal = amounts.iter().sum();

        if positive_sum == Decimal::ZERO {
            continue; // skip transactions with no positive postings
        }

        candidates.push(Candidate { id, date, journal_file, positive_sum });
    }

    let mut pairs: Vec<TransferPair> = Vec::new();
    let mut used = std::collections::HashSet::<usize>::new();

    for i in 0..candidates.len() {
        if used.contains(&i) {
            continue;
        }
        for j in (i + 1)..candidates.len() {
            if used.contains(&j) {
                continue;
            }
            let a = &candidates[i];
            let b = &candidates[j];

            let days_diff = (a.date - b.date).num_days().abs();
            if days_diff > 1 {
                continue;
            }
            if a.positive_sum != b.positive_sum {
                continue;
            }

            // Greedy first-match: takes the first candidate within the ±1 day window.
            // If multiple transactions share the same amount on the same day, only the
            // first pair is linked; the rest remain unmatched.
            pairs.push(TransferPair {
                tx_a_id: a.id,
                tx_a_journal: a.journal_file.clone(),
                tx_b_id: b.id,
                tx_b_journal: b.journal_file.clone(),
                amount: a.positive_sum,
            });
            used.insert(i);
            used.insert(j);
            break;
        }
    }

    Ok(pairs)
}

/// Link two transactions as a transfer pair:
/// 1. Rewrite both journal files with `; glean-transfer-pair: <uuid>`.
/// 2. Update the SQLite cache.
pub fn link_transfer(conn: &Connection, tx_a_id: Uuid, tx_b_id: Uuid) -> Result<()> {
    let pair_uuid = Uuid::new_v4();
    let pair_str = pair_uuid.to_string();

    let journal_a = get_journal_file(conn, tx_a_id)?;
    let journal_b = get_journal_file(conn, tx_b_id)?;

    // Each file write is atomic (tmp + fsync + rename). The irreducible
    // window is between the two renames: if the process dies there,
    // journal_a has the pair UUID and journal_b does not. That's a
    // dangling pair — cosmetically visible as an un-paired transfer in
    // the UI, not data loss. Next re-link overwrites it.
    let text_a = fs::read_to_string(&journal_a)?;
    let new_a = set_transaction_comment(&text_a, tx_a_id, "glean-transfer-pair", &pair_str)?;
    crate::fs_util::atomic_write(std::path::Path::new(&journal_a), new_a)?;

    let text_b = fs::read_to_string(&journal_b)?;
    let new_b = set_transaction_comment(&text_b, tx_b_id, "glean-transfer-pair", &pair_str)?;
    crate::fs_util::atomic_write(std::path::Path::new(&journal_b), new_b)?;

    // Update SQLite cache
    conn.execute(
        "UPDATE transactions SET transfer_pair = ?1 WHERE id = ?2",
        params![pair_str, tx_a_id.to_string()],
    )?;
    conn.execute(
        "UPDATE transactions SET transfer_pair = ?1 WHERE id = ?2",
        params![pair_str, tx_b_id.to_string()],
    )?;

    Ok(())
}
