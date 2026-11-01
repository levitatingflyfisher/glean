use crate::{
    error::Result,
    models::{account::Account, transaction::Transaction},
    parser::{accounts::parse_accounts_file, journal::parse_journal_file},
};
use rusqlite::{params, Connection};
use std::path::PathBuf;

pub fn sync_journals_to_cache(
    conn: &Connection,
    journal_paths: &[PathBuf],
    account_paths: &[PathBuf],
) -> Result<()> {
    for path in account_paths {
        let accounts = parse_accounts_file(path)?;
        insert_accounts(conn, &accounts)?;
    }

    for path in journal_paths {
        let transactions = parse_journal_file(path)?;
        insert_transactions_with_tags(conn, &transactions)?;
    }
    Ok(())
}

/// Filesystem-free twin of [`sync_journals_to_cache`]: load already-parsed
/// accounts and transactions into the in-memory cache with identical INSERT
/// semantics. Powers `GleanStore::from_journal_strs` — the wasm viewer's
/// entry point, where journal text arrives from a browser file-picker and
/// there is no directory to walk.
pub fn sync_parsed_to_cache(
    conn: &Connection,
    transactions: &[Transaction],
    accounts: &[Account],
) -> Result<()> {
    insert_accounts(conn, accounts)?;
    insert_transactions_with_tags(conn, transactions)?;
    Ok(())
}

/// Upsert declared accounts (name + budgeted/trackable flags + owner).
/// `INSERT OR REPLACE` so a re-declared account overrides its flags — the
/// same contract the file-based sync has always had.
fn insert_accounts(conn: &Connection, accounts: &[Account]) -> Result<()> {
    for acct in accounts {
        conn.execute(
            "INSERT OR REPLACE INTO accounts (name, is_budgeted, is_trackable, owner)
             VALUES (?1, ?2, ?3, ?4)",
            params![acct.name, acct.flags.is_budgeted as i64, acct.flags.is_trackable as i64, acct.owner],
        )?;
    }
    Ok(())
}

/// Insert transactions, their postings, and each posting's tags — the shared
/// body used by both the file-based and string-based syncs so their cache
/// contents are byte-for-byte identical.
fn insert_transactions_with_tags(conn: &Connection, transactions: &[Transaction]) -> Result<()> {
    for txn in transactions {
        conn.execute(
            "INSERT OR IGNORE INTO transactions
             (id,date,payee,reviewed,reviewed_by,transfer_pair,reimburses,
              import_source,import_file,import_line,auto_categorized,notes,
              journal_file,journal_line)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14)",
            params![
                txn.id.to_string(), txn.date.format("%Y-%m-%d").to_string(), txn.payee,
                txn.reviewed as i64, txn.reviewed_by,
                txn.transfer_pair.map(|u| u.to_string()),
                txn.reimburses.map(|u| u.to_string()),
                txn.import_source, txn.import_file, txn.import_line,
                txn.auto_categorized as i64, txn.notes,
                txn.journal_file, txn.journal_line,
            ],
        )?;

        for posting in &txn.postings {
            conn.execute(
                "INSERT INTO postings (transaction_id, account, amount, currency)
                 VALUES (?1, ?2, ?3, ?4)",
                params![txn.id.to_string(), posting.account, posting.amount.to_string(), posting.currency],
            )?;
            let posting_id = conn.last_insert_rowid();
            for tag in &posting.tags {
                conn.execute(
                    "INSERT INTO posting_tags (posting_id, tag) VALUES (?1, ?2)",
                    params![posting_id, tag],
                )?;
            }
        }
    }
    Ok(())
}

/// Insert a single transaction (and its postings) into the SQLite cache.
/// Used by GleanStore::add_transaction for manual entries.
/// Posting tags are not inserted (manual transactions have none).
pub fn insert_transaction(conn: &Connection, txn: &Transaction) -> Result<()> {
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
    )?;
    for posting in &txn.postings {
        conn.execute(
            "INSERT INTO postings (transaction_id, account, amount, currency)
             VALUES (?1, ?2, ?3, ?4)",
            params![
                txn.id.to_string(),
                posting.account,
                posting.amount.to_string(),
                posting.currency,
            ],
        )?;
    }
    Ok(())
}
