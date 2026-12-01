use crate::error::Result;
use rusqlite::Connection;

/// Register `glean_fold(text)`: Unicode lower-casing (Rust's
/// `str::to_lowercase`). SQLite's built-in `lower()` folds ASCII only, so a
/// payee filter for "zürich" missed "ZÜRICH". Deterministic, so SQLite may
/// cache it; NULL in, NULL out.
pub fn register_functions(conn: &Connection) -> Result<()> {
    use rusqlite::functions::FunctionFlags;
    conn.create_scalar_function(
        "glean_fold",
        1,
        FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC,
        |ctx| Ok(ctx.get::<Option<String>>(0)?.map(|s| s.to_lowercase())),
    )?;
    Ok(())
}

pub fn initialize_schema(conn: &Connection) -> Result<()> {
    // Use standard DELETE rollback journal (not WAL) so any file-backed cache
    // stays a single self-contained file with zero persistent -wal/-shm
    // sidecars that can corrupt under Syncthing/git/backups. Bulk sync speed
    // comes from wrapping writes in a single BEGIN IMMEDIATE transaction.
    register_functions(conn)?;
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
            tag        TEXT NOT NULL,
            -- 1: written on the transaction (its first line or a comment line
            -- before its postings) and placed on this posting by glean.
            from_tx    INTEGER NOT NULL DEFAULT 0
        );

        CREATE TABLE IF NOT EXISTS accounts (
            name         TEXT PRIMARY KEY,
            is_budgeted  INTEGER NOT NULL DEFAULT 1,
            is_trackable INTEGER NOT NULL DEFAULT 1,
            owner        TEXT,
            kind         TEXT
        );

        -- Things the journals say that glean read but could not act on (a
        -- transaction-level `life:` that could apply to two postings). Rebuilt
        -- with the cache; shown by `glean status`.
        CREATE TABLE IF NOT EXISTS load_warnings (
            file    TEXT NOT NULL,
            line    INTEGER NOT NULL,
            payee   TEXT NOT NULL,
            message TEXT NOT NULL
        );

        CREATE TABLE IF NOT EXISTS categorization_rules (
            id            INTEGER PRIMARY KEY AUTOINCREMENT,
            payee_pattern TEXT NOT NULL,
            account       TEXT NOT NULL,
            source        TEXT NOT NULL,
            created_at    TEXT NOT NULL,
            institution   TEXT
        );

        -- The cache is rebuilt from the journals on every load, so these cost
        -- a few milliseconds at startup and nothing on disk. Without them a
        -- transaction's postings were found by scanning every posting, which
        -- made anything spanning a year quadratic (~0.5 s for 1,700 rows).
        CREATE INDEX IF NOT EXISTS idx_postings_tx      ON postings(transaction_id);
        CREATE INDEX IF NOT EXISTS idx_postings_account ON postings(account);
        CREATE INDEX IF NOT EXISTS idx_tx_date          ON transactions(date);
        CREATE INDEX IF NOT EXISTS idx_tags_posting     ON posting_tags(posting_id);
        CREATE INDEX IF NOT EXISTS idx_postings_tx_cover ON postings(transaction_id, account, amount);
        CREATE INDEX IF NOT EXISTS idx_posting_tags_tag ON posting_tags(tag);
    ")?;
    Ok(())
}
