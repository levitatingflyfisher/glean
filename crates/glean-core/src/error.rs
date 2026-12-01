use thiserror::Error;

#[derive(Error, Debug)]
pub enum GleanError {
    #[error("Journal parse error in {file}:{line}: {message}")]
    ParseError { file: String, line: u32, message: String },

    #[error("Database error: {0}")]
    DatabaseError(#[from] rusqlite::Error),

    #[error("Config error: {0}")]
    ConfigError(String),

    #[error("IO error: {0}")]
    IoError(#[from] std::io::Error),

    #[error("CSV parse error: {0}")]
    CsvError(String),

    /// A statement with nothing in it — no header, no rows. Its own variant
    /// (not `CsvError`) so the message reads plainly and no surface mistakes
    /// it for an unrecognized bank format.
    #[error("{0} is empty — nothing to import")]
    EmptyFile(String),

    #[error("Not found: {0}")]
    NotFound(String),

    #[error("Validation error: {0}")]
    ValidationError(String),

    /// An undo or redo that cannot happen — nothing to step, a newer change in
    /// the way, a file changed outside glean. Its own variant so the sentence,
    /// which says what to do, reaches the user without a prefix.
    #[error("{0}")]
    Undo(String),

    /// Another glean process holds the data directory's write lock.
    ///
    /// Only raised by the non-blocking probe (`DirLock::try_acquire`) — the
    /// mutation path blocks instead, because the other holder is a glean
    /// finishing an atomic rewrite and waiting milliseconds beats telling the
    /// user to try again.
    #[error("Another glean process is writing to this data directory (lock: {path}). \
Close the other glean — or wait for it to finish — and try again.")]
    Locked { path: String },
}

pub type Result<T> = std::result::Result<T, GleanError>;
