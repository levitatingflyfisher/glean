//! What the ledger already holds for a stub: the same stub imported before,
//! and the bank's own deposit of its net.
//!
//! Neither question can use the statement dedup (`importer::duplicates`):
//! that compares the institution leg, ±1 day, same signed amount — and a
//! stub's net leg is exactly the bank deposit's shape, so the first import of
//! every stub would be skipped as a "duplicate" of the deposit it is meant to
//! replace. Stubs are recognised by their own `paystub-*` source instead, and
//! the deposit is looked for on purpose, to be voided.

use super::PAYSTUB_SOURCE_PREFIX;
use crate::{
    error::Result,
    importer::duplicates::DuplicateInfo,
    models::transaction::Transaction,
};
use chrono::NaiveDate;
use rusqlite::{params, Connection};
use rust_decimal::Decimal;
use serde::Serialize;
use std::{path::PathBuf, str::FromStr};
use uuid::Uuid;

/// What became of one net leg's search for its bank deposit.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum DepositStatus {
    /// Exactly one deposit fits; committing the stub voids it.
    Matched { id: Uuid, date: NaiveDate, payee: String, journal_file: PathBuf },
    /// No deposit of this amount near the pay date (not imported yet, or paid
    /// somewhere glean does not track).
    NotFound,
    /// Several deposits fit; none is voided — the household picks.
    Ambiguous { count: usize },
    /// One deposit fits but it carries no `glean-id` line, so it cannot be
    /// voided safely; it is left alone and reported.
    NoId { date: NaiveDate, payee: String },
}

/// One net leg of a stub and the deposit found for it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DepositMatch {
    pub account: String,
    pub amount:  Decimal,
    pub deposit: DepositStatus,
}

fn postings_of(conn: &Connection, id: &str) -> Result<Vec<(String, Decimal)>> {
    let mut stmt = conn.prepare("SELECT account, amount FROM postings WHERE transaction_id = ?1")?;
    let rows = stmt.query_map(params![id], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
    let mut out = Vec::new();
    for row in rows {
        let (a, amt) = row?;
        if let Ok(v) = Decimal::from_str(&amt) {
            out.push((a, v));
        }
    }
    Ok(out)
}

fn income_total<'a>(postings: impl Iterator<Item = (&'a str, Decimal)>) -> Decimal {
    postings
        .filter(|(a, _)| *a == "income" || a.starts_with("income:"))
        .map(|(_, v)| v)
        .sum()
}

/// The stub already in the ledger, if `candidate` was imported before: a
/// `paystub-*` transaction on the same pay date with the same net legs and the
/// same total income. Total income keeps a salary stub and an RSU stub that
/// share a pay date (and, by chance, a net) apart.
pub fn find_paystub_duplicate(
    conn: &Connection,
    candidate: &Transaction,
    net_legs: &[(String, Decimal)],
) -> Result<Option<DuplicateInfo>> {
    let mut stmt = conn.prepare(
        "SELECT id, payee FROM transactions WHERE date = ?1 AND import_source LIKE ?2 ORDER BY id",
    )?;
    let rows = stmt.query_map(
        params![candidate.date.format("%Y-%m-%d").to_string(), format!("{PAYSTUB_SOURCE_PREFIX}%")],
        |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
    )?;
    let want_income = income_total(candidate.postings.iter().map(|p| (p.account.as_str(), p.amount)));
    for row in rows {
        let (id, payee) = row?;
        let postings = postings_of(conn, &id)?;
        let on = |acct: &str| postings.iter().filter(|(a, _)| a == acct).map(|(_, v)| *v).sum::<Decimal>();
        let same_net = net_legs.iter().all(|(acct, amt)| on(acct) == *amt);
        let same_income = income_total(postings.iter().map(|(a, v)| (a.as_str(), *v))) == want_income;
        if same_net && same_income {
            return Ok(Some(DuplicateInfo {
                candidate_index: 0,
                existing_id:     id.parse().unwrap_or_else(|_| Uuid::nil()),
                existing_date:   candidate.date,
                existing_payee:  payee,
                voided:          false,
                existing_source: None,
            }));
        }
    }
    Ok(None)
}

/// For each net leg, the bank's deposit of that amount into that account
/// within `window_days` of the pay date. A stub's own transaction is never a
/// candidate, and one deposit is never matched to two legs.
pub fn match_deposits(
    conn: &Connection,
    pay_date: NaiveDate,
    net_legs: &[(String, Decimal)],
    window_days: u32,
) -> Result<Vec<DepositMatch>> {
    let sql = "
        SELECT t.id, t.date, t.payee, t.journal_file, COALESCE(t.import_source, ''), p.amount
        FROM transactions t
        JOIN postings p ON p.transaction_id = t.id
        WHERE p.account = ?1
          AND t.date BETWEEN date(?2, ?3) AND date(?2, ?4)
        ORDER BY ABS(julianday(t.date) - julianday(?2)), t.date, t.id
    ";
    let mut claimed: Vec<String> = Vec::new();
    let mut out = Vec::with_capacity(net_legs.len());
    for (account, amount) in net_legs {
        let mut stmt = conn.prepare(sql)?;
        let rows = stmt.query_map(
            params![
                account,
                pay_date.format("%Y-%m-%d").to_string(),
                format!("-{window_days} day"),
                format!("+{window_days} day"),
            ],
            |r| Ok((
                r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?,
                r.get::<_, String>(3)?, r.get::<_, String>(4)?, r.get::<_, String>(5)?,
            )),
        )?;
        // Amounts are compared as Decimal in Rust: the journal may write
        // `$2452.6` for $2,452.60.
        let mut hits: Vec<(String, String, String, String)> = Vec::new();
        for row in rows {
            let (id, date, payee, jf, source, amt) = row?;
            if source.starts_with(PAYSTUB_SOURCE_PREFIX) || claimed.contains(&id) { continue; }
            // A row with no journal file is not on disk yet — an earlier
            // file of the same batch preview (`import_preview_batch`) — so
            // there is nothing to void.
            if jf.is_empty() { continue; }
            if Decimal::from_str(&amt).ok() != Some(*amount) { continue; }
            if hits.iter().any(|h| h.0 == id) { continue; }
            hits.push((id, date, payee, jf));
        }
        let deposit = match hits.len() {
            0 => DepositStatus::NotFound,
            1 => {
                let (id, date, payee, jf) = hits.remove(0);
                let date = NaiveDate::parse_from_str(&date, "%Y-%m-%d").unwrap_or(pay_date);
                let has_id = std::fs::read_to_string(&jf)
                    .map(|t| t.contains(&format!("; glean-id: {id}")))
                    .unwrap_or(false);
                match (has_id, id.parse::<Uuid>()) {
                    (true, Ok(uuid)) => {
                        claimed.push(id);
                        DepositStatus::Matched { id: uuid, date, payee, journal_file: PathBuf::from(jf) }
                    }
                    _ => DepositStatus::NoId { date, payee },
                }
            }
            n => DepositStatus::Ambiguous { count: n },
        };
        out.push(DepositMatch { account: account.clone(), amount: *amount, deposit });
    }
    Ok(out)
}

/// The void marker's reason for a deposit a stub replaced. `undo` of the
/// stub's import batch finds the deposits to restore by the batch part, so
/// the wording is load-bearing: see [`batch_marker_needle`].
pub fn void_reason(paystub_id: Uuid, batch_id: &str) -> String {
    format!("covered by paystub {paystub_id} {}", batch_marker_needle(batch_id))
}

/// The part of a void reason that names the import batch.
pub fn batch_marker_needle(batch_id: &str) -> String {
    format!("(import batch {batch_id})")
}
