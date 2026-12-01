use crate::{
    db::queries::get_journal_file,
    error::{GleanError, Result},
    journal_rewriter::set_transaction_comment,
};
use crate::store::GleanStore;
use rusqlite::params;
use uuid::Uuid;

/// Link a child transaction as a reimbursement of a parent expense:
/// 1. Rewrite the child's journal file with `; glean-reimbursement-of: <parent-uuid>`.
/// 2. Update the SQLite cache.
///
/// The parent's journal file is NOT modified — the link is one-way (child → parent).
///
/// Report `C:C-10`: only the child id used to be resolved, so any uuid at all
/// was accepted as the parent and written straight into the journal. A
/// non-existent parent became a dangling reference in the file VISION.md calls
/// the single source of truth, surviving every reload, and
/// `reimbursements_for(<ghost>)` duly returned the child. Self-reimbursement was
/// accepted too. There is no unlink — `set_transaction_comment` replaces the tag
/// silently — so a mistake could only be corrected by hand-editing the journal.
/// Both are refused now, before the write.
pub fn link_reimbursement(
    store: &mut GleanStore,
    child_id: Uuid,
    parent_id: Uuid,
) -> Result<()> {
    if child_id == parent_id {
        return Err(GleanError::ValidationError(
            "cannot link a transaction as a reimbursement of itself".into(),
        ));
    }

    let parent_str = parent_id.to_string();
    let journal = get_journal_file(store.conn(), child_id)?;
    // Resolve the parent as well; its journal file is not needed, only the proof
    // that the transaction the tag will point at actually exists.
    get_journal_file(store.conn(), parent_id)?;

    // WP-31: the write goes through the store's primitive — the data
    // directory's lock is held for the read-transform-write, and the staleness
    // fingerprint is refreshed with what we wrote. The write itself is still
    // atomic (tmp + fsync + rename): if the process dies between it and the
    // SQLite update, the tag is durable on disk and the next cache rebuild
    // picks it up from the journal.
    let tag = parent_str.clone();
    store.rewrite_journal(std::path::Path::new(&journal), move |text| {
        set_transaction_comment(text, child_id, "glean-reimbursement-of", &tag)
    })?;

    store.conn().execute(
        "UPDATE transactions SET reimburses = ?1 WHERE id = ?2",
        params![parent_str, child_id.to_string()],
    )?;

    Ok(())
}
