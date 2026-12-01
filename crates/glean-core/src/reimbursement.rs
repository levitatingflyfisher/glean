use crate::{
    error::{GleanError, Result},
    journal_rewriter::set_transaction_comment_with_key,
    parser::journal::derived_id_key,
    store::GleanStore,
};
use std::path::Path;
use uuid::Uuid;

/// Link a child transaction as a reimbursement of a parent expense:
/// 1. Rewrite the child's journal file with `; glean-reimbursement-of: <parent-uuid>`.
/// 2. Rebuild the in-memory `LedgerIndex` from disk so file and index never diverge.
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
    let journal = store.index().get_journal_file(child_id)?;
    let _ = store.index().get_journal_file(parent_id)?;
    let id_key = derived_id_key(Path::new(&journal), store.journal_dir_path());
    let jf = journal.clone();

    let tag = parent_str.clone();
    store.rewrite_journal(Path::new(&journal), move |text| {
        set_transaction_comment_with_key(text, child_id, "glean-reimbursement-of", &tag, &jf, &id_key)
    })?;

    store.rebuild_cache()
}
