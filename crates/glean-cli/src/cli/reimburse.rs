use anyhow::Result;
use glean_core::store::GleanStore;
use std::path::PathBuf;
use uuid::Uuid;

pub fn run(dir: PathBuf, child_id: Uuid, parent_id: Uuid) -> Result<()> {
    let store = GleanStore::from_dir(&dir)?;
    store.link_reimbursement(child_id, parent_id)?;
    println!("Linked: {} reimburses {}", child_id, parent_id);
    Ok(())
}
