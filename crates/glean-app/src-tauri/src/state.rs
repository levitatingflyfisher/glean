use glean_core::store::{GleanStore, ImportPreview};
use std::path::PathBuf;
use std::sync::Mutex;

/// A parsed-but-uncommitted import, and the token that identifies it.
///
/// The token is what makes the preview→commit handoff safe now that commands
/// run concurrently on the blocking pool (WP-31a). There is one slot, so two
/// previews in flight are last-writer-wins — and because a preview releases the
/// store lock before it writes the slot, the slot order and the order the
/// frontend renders the responses in can diverge. A commit that just `take()`s
/// whatever is in the slot can therefore write a file the user never saw.
///
/// Each preview mints a fresh token, returns it in its DTO, and stores it
/// beside the preview here; each commit presents the token of the preview it is
/// actually showing. Mismatch is refused, so the ordering stops mattering.
pub type Pending<T> = Option<(String, T)>;

pub struct AppState {
    pub store:                 Mutex<Option<GleanStore>>,
    pub pending_import:        Mutex<Pending<ImportPreview>>,
    pub pending_folder_import: Mutex<Pending<Vec<ImportPreview>>>,
    /// The statement file the user last picked or shared. The page never
    /// names it; the column-mapping commands read it from here.
    pub picked_statement:      Mutex<Option<PathBuf>>,
    /// The folder the user last picked (or chose on a phone) in the journal
    /// setup step. The page never names it; probing, setting up and opening
    /// the journal there all read it from here.
    pub picked_dir:            Mutex<Option<PathBuf>>,
}

impl AppState {
    pub fn new() -> Self {
        Self {
            store:                 Mutex::new(None),
            pending_import:        Mutex::new(None),
            pending_folder_import: Mutex::new(None),
            picked_statement:      Mutex::new(None),
            picked_dir:            Mutex::new(None),
        }
    }
}
