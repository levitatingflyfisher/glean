use crate::{
    error::Result,
    models::{account::Account, transaction::Transaction},
    parser::{accounts::parse_accounts_file, journal::parse_journal_file_with_tx_tags},
};
use rusqlite::{params, Connection};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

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

/// `journal_dir` is the root the journal paths were collected from. It is not
/// used to find them: it is what an id-less transaction's derived id is keyed
/// against, so the key is the journal's portable relative name rather than a
/// mount-dependent absolute path.
pub fn sync_journals_to_cache(
    conn: &Connection,
    journal_dir: &Path,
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
        parsed_txns.push(parse_journal_file_with_tx_tags(path, journal_dir)?);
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
/// accounts and transactions (each with its transaction-level tags) into the
/// in-memory cache with identical INSERT semantics. Powers
/// `GleanStore::from_journal_strs`, the wasm viewer entry point where journal
/// text arrives from a browser file-picker.
pub fn sync_parsed_to_cache(
    conn: &Connection,
    transactions: &[(Transaction, Vec<String>)],
    accounts: &[Account],
) -> Result<()> {
    let tx = BulkTx::begin(conn)?;
    insert_accounts(conn, accounts)?;
    insert_transactions_with_tags(conn, transactions)?;
    tx.commit()
}

/// Upsert declared accounts (name, budgeted/trackable flags, owner, kind).
/// `INSERT OR REPLACE` so a re-declared account overrides its flags.
fn insert_accounts(conn: &Connection, accounts: &[Account]) -> Result<()> {
    if accounts.is_empty() {
        return Ok(());
    }
    let mut stmt = conn.prepare_cached(
        "INSERT OR REPLACE INTO accounts (name, is_budgeted, is_trackable, owner, kind)
         VALUES (?1, ?2, ?3, ?4, ?5)",
    )?;
    for acct in accounts {
        stmt.execute(params![
            acct.name,
            acct.flags.is_budgeted as i64,
            acct.flags.is_trackable as i64,
            acct.owner,
            acct.kind.map(|k| k.as_str())
        ])?;
    }
    Ok(())
}

/// Insert transactions, their postings, and each posting's tags inside a
/// caller-held transaction using cached prepared statements and reused
/// formatting buffers.
fn insert_transactions_with_tags(conn: &Connection, transactions: &[(Transaction, Vec<String>)]) -> Result<()> {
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
    let mut tx_tag_stmt = conn.prepare_cached(
        "INSERT INTO posting_tags (posting_id, tag, from_tx) VALUES (?1, ?2, 1)",
    )?;
    let mut warn_stmt = conn.prepare_cached(
        "INSERT INTO load_warnings (file, line, payee, message) VALUES (?1, ?2, ?3, ?4)",
    )?;

    let mut id_buf = uuid::Uuid::encode_buffer();
    let mut tp_buf = uuid::Uuid::encode_buffer();
    let mut re_buf = uuid::Uuid::encode_buffer();
    let mut date_buf = String::with_capacity(10);
    let mut amt_buf = String::with_capacity(24);

    for (txn, tx_tags) in transactions {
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

        let inserted = tx_stmt.execute(params![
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

        // The transaction row goes in with `INSERT OR IGNORE`, its postings
        // with a plain `INSERT`. A second transaction carrying an id already
        // in the cache would therefore lose its own date, payee and metadata
        // while its postings were bolted onto the first: a chimera that
        // reported one month's spending under another month's date and picked
        // its winner by directory order.
        //
        // `INSERT OR IGNORE` affecting zero rows means the id is already
        // present (`id` is the table's only unique constraint). Refuse:
        // glean neither merges the two records nor mints a fresh id for the
        // second, because either would guess at which of two contradictory
        // entries the user meant. The message names both journals so the user
        // can go and look at them.
        if inserted == 0 {
            let existing: (String, u32) = conn.query_row(
                "SELECT journal_file, journal_line FROM transactions WHERE id = ?1",
                params![tx_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?;
            return Err(crate::error::GleanError::ParseError {
                file: txn.journal_file.clone(),
                line: txn.journal_line,
                message: format!(
                    "duplicate glean-id {}: already used by the transaction at {}:{}. \
                     Two transactions cannot share an id: give this one a fresh \
                     `; glean-id:`, or delete the line and let glean derive one.",
                    txn.id, existing.0, existing.1
                ),
            });
        }

        // Transaction-level spreading tags go to the posting each applies
        // to, in the cache only: the journal and the model stay exactly
        // as written. One that cannot be placed is a load warning.
        let (placed, warnings) = if tx_tags.is_empty() {
            (Vec::new(), Vec::new())
        } else {
            let legs: Vec<(&str, rust_decimal::Decimal, &[String])> =
                txn.postings.iter().map(|p| (p.account.as_str(), p.amount, p.tags.as_slice())).collect();
            crate::analytics::basis::resolve_tx_tags(&legs, tx_tags)
        };
        // A `spread-end` glean cannot use is ignored by the report; the
        // warning is the only sign of it. Read over the tags in force:
        // the postings' own and the transaction's that were placed.
        let in_force: Vec<&str> = txn
            .postings
            .iter()
            .flat_map(|p| p.tags.iter())
            .chain(placed.iter().map(|(_, t)| t))
            .map(String::as_str)
            .collect();
        let end_warnings = crate::analytics::basis::spread_end_warnings(txn.date, &in_force);
        for message in warnings.into_iter().chain(end_warnings) {
            warn_stmt.execute(params![txn.journal_file, txn.journal_line, txn.payee, message])?;
        }

        for (i, posting) in txn.postings.iter().enumerate() {
            amt_buf.clear();
            let _ = write!(&mut amt_buf, "{}", posting.amount);
            post_stmt.execute(params![
                tx_id,
                posting.account,
                amt_buf.as_str(),
                posting.currency,
            ])?;
            let has_placed = placed.iter().any(|(j, _)| *j == i);
            if !posting.tags.is_empty() || has_placed {
                let posting_id = conn.last_insert_rowid();
                for tag in &posting.tags {
                    tag_stmt.execute(params![posting_id, tag])?;
                }
                // Marked as the transaction's, so a tag edit that can only
                // touch posting lines refuses it rather than dropping the row.
                for (_, tag) in placed.iter().filter(|(j, _)| *j == i) {
                    tx_tag_stmt.execute(params![posting_id, tag])?;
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
        // As the writer wrote it, so the cache matches the file.
        crate::importer::writer::journal_payee(&txn.payee),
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
