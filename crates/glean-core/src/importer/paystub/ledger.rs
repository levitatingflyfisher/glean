//! What the ledger already holds for a paystub: the same stub imported before,
//! and the bank's own deposit of its net.

use super::PAYSTUB_SOURCE_PREFIX;
use crate::{
    error::Result,
    importer::duplicates::DuplicateInfo,
    index::LedgerIndex,
    models::transaction::Transaction,
};
use chrono::NaiveDate;
use rust_decimal::Decimal;
use serde::Serialize;
use std::path::PathBuf;
use uuid::Uuid;

/// What became of one net leg's search for its bank deposit.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum DepositStatus {
    Matched { id: Uuid, date: NaiveDate, payee: String, journal_file: PathBuf },
    NotFound,
    Ambiguous { count: usize },
    NoId { date: NaiveDate, payee: String },
}

/// One net leg of a stub and the deposit found for it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DepositMatch {
    pub account: String,
    pub amount: Decimal,
    pub deposit: DepositStatus,
}

fn income_total<'a>(postings: impl Iterator<Item = (&'a str, Decimal)>) -> Decimal {
    postings
        .filter(|(a, _)| *a == "income" || a.starts_with("income:"))
        .map(|(_, v)| v)
        .sum()
}

pub fn find_paystub_duplicate(
    index: &LedgerIndex,
    candidate: &Transaction,
    net_legs: &[(String, Decimal)],
) -> Result<Option<DuplicateInfo>> {
    let want_income = income_total(candidate.postings.iter().map(|p| (p.account.as_str(), p.amount)));
    for (tx_idx, tx) in index.transactions.iter().enumerate() {
        if tx.date != candidate.date {
            continue;
        }
        if !tx
            .import_source
            .as_deref()
            .is_some_and(|s| s.starts_with(PAYSTUB_SOURCE_PREFIX))
        {
            continue;
        }
        let postings = index.postings_of(tx_idx);
        let on = |acct: &str| -> Decimal {
            postings
                .iter()
                .filter(|p| index.account_name(p.account_id) == acct)
                .map(|p| p.amount)
                .sum()
        };
        let same_net = net_legs.iter().all(|(acct, amt)| on(acct) == *amt);
        let same_income = income_total(
            postings
                .iter()
                .map(|p| (index.account_name(p.account_id), p.amount)),
        ) == want_income;
        if same_net && same_income {
            return Ok(Some(DuplicateInfo {
                candidate_index: 0,
                existing_id: tx.id,
                existing_date: candidate.date,
                existing_payee: tx.payee.clone(),
                voided: false,
                existing_source: None,
            }));
        }
    }
    Ok(None)
}

pub fn match_deposits(
    index: &LedgerIndex,
    pay_date: NaiveDate,
    net_legs: &[(String, Decimal)],
    window_days: u32,
) -> Result<Vec<DepositMatch>> {
    let mut claimed: Vec<Uuid> = Vec::new();
    let mut out = Vec::with_capacity(net_legs.len());
    for (account, amount) in net_legs {
        let Some(&acct_id) = index.account_ids.get(account.as_str()) else {
            out.push(DepositMatch {
                account: account.clone(),
                amount: *amount,
                deposit: DepositStatus::NotFound,
            });
            continue;
        };
        let mut hits: Vec<(u64, NaiveDate, String, Uuid, String, String)> = Vec::new();
        for (tx_idx, tx) in index.transactions.iter().enumerate() {
            let dist = (tx.date - pay_date).num_days().unsigned_abs();
            if dist > u64::from(window_days) {
                continue;
            }
            let source = tx.import_source.as_deref().unwrap_or("");
            if source.starts_with(PAYSTUB_SOURCE_PREFIX) || claimed.contains(&tx.id) {
                continue;
            }
            if tx.journal_file.is_empty() {
                continue;
            }
            let matched = index
                .postings_of(tx_idx)
                .iter()
                .any(|p| p.account_id == acct_id && p.amount == *amount);
            if matched && !hits.iter().any(|h| h.3 == tx.id) {
                hits.push((
                    dist,
                    tx.date,
                    tx.id.to_string(),
                    tx.id,
                    tx.payee.clone(),
                    tx.journal_file.clone(),
                ));
            }
        }
        hits.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)).then_with(|| a.2.cmp(&b.2)));

        let deposit = match hits.len() {
            0 => DepositStatus::NotFound,
            1 => {
                let (_, date, _, uuid, payee, jf) = hits.remove(0);
                let has_id = std::fs::read_to_string(&jf)
                    .map(|t| t.contains(&format!("; glean-id: {uuid}")))
                    .unwrap_or(false);
                if has_id {
                    claimed.push(uuid);
                    DepositStatus::Matched {
                        id: uuid,
                        date,
                        payee,
                        journal_file: PathBuf::from(jf),
                    }
                } else {
                    DepositStatus::NoId { date, payee }
                }
            }
            n => DepositStatus::Ambiguous { count: n },
        };
        out.push(DepositMatch {
            account: account.clone(),
            amount: *amount,
            deposit,
        });
    }
    Ok(out)
}

pub fn void_reason(paystub_id: Uuid, batch_id: &str) -> String {
    format!("covered by paystub {paystub_id} {}", batch_marker_needle(batch_id))
}

pub fn batch_marker_needle(batch_id: &str) -> String {
    format!("(import batch {batch_id})")
}
