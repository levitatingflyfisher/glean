use crate::{
    db::queries::get_journal_file,
    error::Result,
    journal_rewriter::set_transaction_comment,
};
use rusqlite::{params, Connection};
use std::fs;
use uuid::Uuid;

/// Link a child transaction as a reimbursement of a parent expense:
/// 1. Rewrite the child's journal file with `; glean-reimbursement-of: <parent-uuid>`.
/// 2. Update the SQLite cache.
///
/// The parent's journal file is NOT modified — the link is one-way (child → parent).
pub fn link_reimbursement(conn: &Connection, child_id: Uuid, parent_id: Uuid) -> Result<()> {
    let parent_str = parent_id.to_string();
    let journal = get_journal_file(conn, child_id)?;

    // Journal write is atomic (tmp + fsync + rename). If the process
    // dies between the journal write and the SQLite update, the tag is
    // durable on disk — next cache rebuild picks it up from the journal.
    let text = fs::read_to_string(&journal)?;
    let new_text = set_transaction_comment(&text, child_id, "glean-reimbursement-of", &parent_str)?;
    crate::fs_util::atomic_write(std::path::Path::new(&journal), new_text)?;

    conn.execute(
        "UPDATE transactions SET reimburses = ?1 WHERE id = ?2",
        params![parent_str, child_id.to_string()],
    )?;

    Ok(())
}
