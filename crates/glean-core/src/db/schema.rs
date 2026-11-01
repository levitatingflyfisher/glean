use crate::error::Result;
use rusqlite::Connection;

pub fn initialize_schema(conn: &Connection) -> Result<()> {
    // Use standard DELETE rollback journal (not WAL) so any file-backed cache
    // stays a single self-contained file with zero persistent -wal/-shm
    // sidecars that can corrupt under Syncthing/git/backups. Bulk sync speed
    // comes from wrapping writes in a single BEGIN IMMEDIATE transaction.
    conn.execute_batch("
        PRAGMA journal_mode = DELETE;
        PRAGMA synchronous = NORMAL;
        PRAGMA temp_store = MEMORY;
        PRAGMA mmap_size = 268435456;
        PRAGMA cache_size = -16000;
        PRAGMA foreign_keys = ON;

        CREATE TABLE IF NOT EXISTS transactions (
            id               TEXT PRIMARY KEY,
            date             TEXT NOT NULL,
            payee            TEXT NOT NULL,
            description      TEXT,
            reviewed         INTEGER NOT NULL DEFAULT 0,
            reviewed_by      TEXT,
            transfer_pair    TEXT,
            reimburses       TEXT,
            import_source    TEXT,
            import_file      TEXT,
            import_line      INTEGER,
            notes            TEXT,
            auto_categorized INTEGER NOT NULL DEFAULT 0,
            journal_file     TEXT NOT NULL,
            journal_line     INTEGER NOT NULL
        );

        CREATE TABLE IF NOT EXISTS postings (
            id             INTEGER PRIMARY KEY AUTOINCREMENT,
            transaction_id TEXT NOT NULL REFERENCES transactions(id) ON DELETE CASCADE,
            account        TEXT NOT NULL,
            amount         TEXT NOT NULL,
            currency       TEXT NOT NULL DEFAULT 'USD'
        );

        CREATE TABLE IF NOT EXISTS posting_tags (
            posting_id INTEGER NOT NULL REFERENCES postings(id) ON DELETE CASCADE,
            tag        TEXT NOT NULL
        );

        CREATE TABLE IF NOT EXISTS accounts (
            name         TEXT PRIMARY KEY,
            is_budgeted  INTEGER NOT NULL DEFAULT 1,
            is_trackable INTEGER NOT NULL DEFAULT 1,
            owner        TEXT
        );

        CREATE TABLE IF NOT EXISTS categorization_rules (
            id            INTEGER PRIMARY KEY AUTOINCREMENT,
            payee_pattern TEXT NOT NULL,
            account       TEXT NOT NULL,
            source        TEXT NOT NULL,
            created_at    TEXT NOT NULL,
            institution   TEXT
        );

        CREATE INDEX IF NOT EXISTS idx_transactions_date ON transactions(date);
        CREATE INDEX IF NOT EXISTS idx_postings_tx_cover ON postings(transaction_id, account, amount);
        CREATE INDEX IF NOT EXISTS idx_posting_tags_tag ON posting_tags(tag);
    ")?;
    Ok(())
}
