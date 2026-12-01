use glean_core::store::{GleanStore, ImportPreview};
use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::Mutex;

/// Maximum live capability handles retained in [`CapabilityTable`].
pub const MAX_CAPABILITIES: usize = 32;

/// One capability stored in [`CapabilityTable`] (`GL-11`).
#[derive(Debug, Clone)]
pub enum Capability {
    ImportPreview(ImportPreview),
    FolderImport(Vec<ImportPreview>),
    PickedStatement(PathBuf),
    PickedDir(PathBuf),
}

/// Bounded capability table replacing the 4 single-slot `Mutex<Option<...>>`
/// globals (`GL-11`).
///
/// Preview handles are borrowed on validation/commit and evicted ONLY after
/// commit succeeds, so a failed override validation never destroys a preview
/// the user is actively editing.
#[derive(Debug, Default)]
pub struct CapabilityTable {
    entries: HashMap<String, Capability>,
    order: VecDeque<String>,
    latest_statement: Option<String>,
    latest_dir: Option<String>,
}

impl CapabilityTable {
    pub fn insert(&mut self, cap: Capability) -> String {
        let token = uuid::Uuid::new_v4().to_string();
        self.insert_with_token(token.clone(), cap);
        token
    }

    pub fn insert_with_token(&mut self, token: String, cap: Capability) {
        match &cap {
            Capability::PickedStatement(_) => self.latest_statement = Some(token.clone()),
            Capability::PickedDir(_) => self.latest_dir = Some(token.clone()),
            _ => {}
        }
        if !self.entries.contains_key(&token) {
            self.order.push_back(token.clone());
        }
        self.entries.insert(token, cap);
        while self.entries.len() > MAX_CAPABILITIES {
            if let Some(oldest) = self.order.pop_front() {
                if self.latest_statement.as_deref() == Some(oldest.as_str()) {
                    self.latest_statement = None;
                }
                if self.latest_dir.as_deref() == Some(oldest.as_str()) {
                    self.latest_dir = None;
                }
                self.entries.remove(&oldest);
            } else {
                break;
            }
        }
    }

    pub fn borrow_import_preview(&self, token: &str) -> Result<ImportPreview, &'static str> {
        match self.entries.get(token) {
            Some(Capability::ImportPreview(p)) => Ok(p.clone()),
            _ => {
                let any_preview = self
                    .entries
                    .values()
                    .any(|c| matches!(c, Capability::ImportPreview(_)));
                if any_preview {
                    Err(STALE_PREVIEW)
                } else {
                    Err(NO_PENDING_IMPORT)
                }
            }
        }
    }

    pub fn borrow_folder_import(&self, token: &str) -> Result<Vec<ImportPreview>, &'static str> {
        match self.entries.get(token) {
            Some(Capability::FolderImport(p)) => Ok(p.clone()),
            _ => {
                let any_folder = self
                    .entries
                    .values()
                    .any(|c| matches!(c, Capability::FolderImport(_)));
                if any_folder {
                    Err(STALE_PREVIEW)
                } else {
                    Err(NO_PENDING_FOLDER)
                }
            }
        }
    }

    pub fn latest_picked_statement(&self) -> Option<PathBuf> {
        let key = self.latest_statement.as_deref()?;
        match self.entries.get(key) {
            Some(Capability::PickedStatement(p)) => Some(p.clone()),
            _ => None,
        }
    }

    pub fn latest_picked_dir(&self) -> Option<PathBuf> {
        let key = self.latest_dir.as_deref()?;
        match self.entries.get(key) {
            Some(Capability::PickedDir(p)) => Some(p.clone()),
            _ => None,
        }
    }

    /// Evict a capability handle after its commit has succeeded.
    pub fn evict(&mut self, token: &str) -> bool {
        if self.latest_statement.as_deref() == Some(token) {
            self.latest_statement = None;
        }
        if self.latest_dir.as_deref() == Some(token) {
            self.latest_dir = None;
        }
        self.order.retain(|t| t != token);
        self.entries.remove(token).is_some()
    }

    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.entries.len()
    }
}

pub const STALE_PREVIEW: &str = "preview is stale - open the file again";
pub const NO_PENDING_IMPORT: &str = "nothing is waiting to be imported - open the file again";
pub const NO_PENDING_FOLDER: &str = "nothing is waiting to be imported - open the folder again";

pub struct AppState {
    pub store: Mutex<Option<GleanStore>>,
    pub capabilities: Mutex<CapabilityTable>,
    /// Direct in-process queue of shared statement paths on Android (`GL-08`),
    /// replacing the `pending_share.txt` disk marker file.
    pub pending_shares: Mutex<VecDeque<PathBuf>>,
}

impl AppState {
    pub fn new() -> Self {
        Self {
            store: Mutex::new(None),
            capabilities: Mutex::new(CapabilityTable::default()),
            pending_shares: Mutex::new(VecDeque::new()),
        }
    }

    pub fn enqueue_shared_path(&self, path: PathBuf) -> Result<(), String> {
        let mut q = self
            .pending_shares
            .lock()
            .map_err(|_| "pending-shares lock poisoned".to_string())?;
        if q.len() >= MAX_CAPABILITIES {
            q.pop_front();
        }
        q.push_back(path);
        Ok(())
    }

    pub fn pop_shared_path(&self) -> Result<Option<PathBuf>, String> {
        let mut q = self
            .pending_shares
            .lock()
            .map_err(|_| "pending-shares lock poisoned".to_string())?;
        Ok(q.pop_front())
    }
}
