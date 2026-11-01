use glean_core::store::{GleanStore, ImportPreview};
use std::{path::PathBuf, sync::Mutex};

pub struct AppState {
    pub store:                 Mutex<Option<GleanStore>>,
    pub pending_import:        Mutex<Option<ImportPreview>>,
    pub pending_folder_import: Mutex<Option<Vec<ImportPreview>>>,
    pub journal_dir:           Mutex<Option<PathBuf>>,
    /// The statement file the user last picked or shared. The page never
    /// names it; the column-mapping commands read it from here.
    pub picked_statement:      Mutex<Option<PathBuf>>,
}

impl AppState {
    pub fn new() -> Self {
        Self {
            store:                 Mutex::new(None),
            pending_import:        Mutex::new(None),
            pending_folder_import: Mutex::new(None),
            journal_dir:           Mutex::new(None),
            picked_statement:      Mutex::new(None),
        }
    }
}
