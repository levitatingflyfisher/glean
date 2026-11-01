use crate::{
    error::Result,
    models::{account::Account, transaction::Transaction},
    parser::{accounts::parse_accounts_file, journal::parse_journal_file},
};
use rusqlite::{params, Connection};
use std::fmt::Write as _;
use std::path::PathBuf;

/// RAII transaction guard over `&Connection` that wraps bulk sync writes in a
/// single `BEGIN IMMEDIATE ... COMMIT` transaction (or a `SAVEPOINT` if the
/// caller already holds an open transaction), automatically rolling back on
/// error.
struct BulkTx<'a> {
    conn: &'a Connection,
    nested: bool,
    committed: bool,
}

impl<'a> BulkTx<'a> {
    fn begin(conn: &'a Connection) -> Result<Self> {
        let nested = !conn.is_autocommit();
        if nested {
            conn.execute_batch("SAVEPOINT glean_bulk_sync")?;
        } else {
            conn.execute_batch("BEGIN IMMEDIATE")?;
        }
        Ok(Self {
            conn,
            nested,
            committed: false,
        })
    }

    fn commit(mut self) -> Result<()> {
        if self.nested {
            self.conn.execute_batch("RELEASE SAVEPOINT glean_bulk_sync")?;
        } else {
            self.conn.execute_batch("COMMIT")?;
        }
        self.committed = true;
        Ok(())
    }
}

impl Drop for BulkTx<'_> {
    fn drop(&mut self) {
        if !self.committed {
            if self.nested {
                let _ = self
                    .conn
                    .execute_batch("ROLLBACK TO SAVEPOINT glean_bulk_sync; RELEASE SAVEPOINT glean_bulk_sync");
            } else {
                let _ = self.conn.execute_batch("ROLLBACK");
            }
        }
    }
}

pub fn sync_journals_to_cache(
    conn: &Connection,
    journal_paths: &[PathBuf],
    account_paths: &[PathBuf],
) -> Result<()> {
    // Parse files before opening the SQLite write transaction so we hold the
    // write lock only for the batched inserts.
    let mut parsed_accounts = Vec::with_capacity(account_paths.len());
    for path in account_paths {
        parsed_accounts.push(parse_accounts_file(path)?);
    }
    let mut parsed_txns = Vec::with_capacity(journal_paths.len());
    for path in journal_paths {
        parsed_txns.push(parse_journal_file(path)?);
    }

    let tx = BulkTx::begin(conn)?;
    for accounts in &parsed_accounts {
        insert_accounts(conn, accounts)?;
    }
    for transactions in &parsed_txns {
        insert_transactions_with_tags(conn, transactions)?;
    }
    tx.commit()
}

/// Filesystem-free twin of [`sync_journals_to_cache`]: load already-parsed
/// accounts and transactions into the in-memory cache with identical INSERT
/// semantics. Powers `GleanStore::from_journal_strs`, the wasm viewer entry
/// point where journal text arrives from a browser file-picker.
pub fn sync_parsed_to_cache(
    conn: &Connection,
    transactions: &[Transaction],
    accounts: &[Account],
) -> Result<()> {
    let tx = BulkTx::begin(conn)?;
    insert_accounts(conn, accounts)?;
    insert_transactions_with_tags(conn, transactions)?;
    tx.commit()
}

/// Upsert declared accounts (name + budgeted/trackable flags + owner).
/// `INSERT OR REPLACE` so a re-declared account overrides its flags.
fn insert_accounts(conn: &Connection, accounts: &[Account]) -> Result<()> {
    if accounts.is_empty() {
        return Ok(());
    }
    let mut stmt = conn.prepare_cached(
        "INSERT OR REPLACE INTO accounts (name, is_budgeted, is_trackable, owner)
         VALUES (?1, ?2, ?3, ?4)",
    )?;
    for acct in accounts {
        stmt.execute(params![
            acct.name,
            acct.flags.is_budgeted as i64,
            acct.flags.is_trackable as i64,
            acct.owner
        ])?;
    }
    Ok(())
}

/// Insert transactions, their postings, and each posting's tags inside a
/// caller-held transaction using cached prepared statements and stack/reused
/// formatting buffers.
fn insert_transactions_with_tags(conn: &Connection, transactions: &[Transaction]) -> Result<()> {
    if transactions.is_empty() {
        return Ok(());
    }
    let mut tx_stmt = conn.prepare_cached(
        "INSERT OR IGNORE INTO transactions
         (id,date,payee,reviewed,reviewed_by,transfer_pair,reimburses,
          import_source,import_file,import_line,auto_categorized,notes,
          journal_file,journal_line)
         VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14)",
    )?;
    let mut post_stmt = conn.prepare_cached(
        "INSERT INTO postings (transaction_id, account, amount, currency)
         VALUES (?1, ?2, ?3, ?4)",
    )?;
    let mut tag_stmt = conn.prepare_cached(
        "INSERT INTO posting_tags (posting_id, tag) VALUES (?1, ?2)",
    )?;

    let mut id_buf = uuid::Uuid::encode_buffer();
    let mut tp_buf = uuid::Uuid::encode_buffer();
    let mut re_buf = uuid::Uuid::encode_buffer();
    let mut date_buf = String::with_capacity(10);
    let mut amt_buf = String::with_capacity(24);

    for txn in transactions {
        let tx_id: &str = txn.id.hyphenated().encode_lower(&mut id_buf);
        date_buf.clear();
        let _ = write!(&mut date_buf, "{}", txn.date.format("%Y-%m-%d"));

        let transfer_pair = txn
            .transfer_pair
            .as_ref()
            .map(|u| u.hyphenated().encode_lower(&mut tp_buf) as &str);
        let reimburses = txn
            .reimburses
            .as_ref()
            .map(|u| u.hyphenated().encode_lower(&mut re_buf) as &str);

        tx_stmt.execute(params![
            tx_id,
            date_buf.as_str(),
            txn.payee,
            txn.reviewed as i64,
            txn.reviewed_by,
            transfer_pair,
            reimburses,
            txn.import_source,
            txn.import_file,
            txn.import_line,
            txn.auto_categorized as i64,
            txn.notes,
            txn.journal_file,
            txn.journal_line,
        ])?;

        for posting in &txn.postings {
            amt_buf.clear();
            let _ = write!(&mut amt_buf, "{}", posting.amount);
            post_stmt.execute(params![
                tx_id,
                posting.account,
                amt_buf.as_str(),
                posting.currency,
            ])?;
            if !posting.tags.is_empty() {
                let posting_id = conn.last_insert_rowid();
                for tag in &posting.tags {
                    tag_stmt.execute(params![posting_id, tag])?;
                }
            }
        }
    }
    Ok(())
}

/// Insert a single transaction (and its postings) into the SQLite cache.
/// Used by GleanStore::add_transaction for manual entries.
/// Posting tags are not inserted (manual transactions have none).
pub fn insert_transaction(conn: &Connection, txn: &Transaction) -> Result<()> {
    let tx = BulkTx::begin(conn)?;
    let mut tx_stmt = conn.prepare_cached(
        "INSERT OR IGNORE INTO transactions
         (id,date,payee,reviewed,reviewed_by,transfer_pair,reimburses,
          import_source,import_file,import_line,auto_categorized,notes,
          journal_file,journal_line)
         VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14)",
    )?;
    let mut post_stmt = conn.prepare_cached(
        "INSERT INTO postings (transaction_id, account, amount, currency)
         VALUES (?1, ?2, ?3, ?4)",
    )?;

    let mut id_buf = uuid::Uuid::encode_buffer();
    let mut tp_buf = uuid::Uuid::encode_buffer();
    let mut re_buf = uuid::Uuid::encode_buffer();
    let tx_id: &str = txn.id.hyphenated().encode_lower(&mut id_buf);
    let date_str = txn.date.format("%Y-%m-%d").to_string();
    let transfer_pair = txn
        .transfer_pair
        .as_ref()
        .map(|u| u.hyphenated().encode_lower(&mut tp_buf) as &str);
    let reimburses = txn
        .reimburses
        .as_ref()
        .map(|u| u.hyphenated().encode_lower(&mut re_buf) as &str);

    tx_stmt.execute(params![
        tx_id,
        date_str,
        txn.payee,
        txn.reviewed as i64,
        txn.reviewed_by,
        transfer_pair,
        reimburses,
        txn.import_source,
        txn.import_file,
        txn.import_line,
        txn.auto_categorized as i64,
        txn.notes,
        txn.journal_file,
        txn.journal_line,
    ])?;

    let mut amt_buf = String::with_capacity(24);
    for posting in &txn.postings {
        amt_buf.clear();
        let _ = write!(&mut amt_buf, "{}", posting.amount);
        post_stmt.execute(params![
            tx_id,
            posting.account,
            amt_buf.as_str(),
            posting.currency,
        ])?;
    }
    tx.commit()
}
