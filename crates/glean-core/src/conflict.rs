use std::path::{Path, PathBuf};

/// Return all Syncthing conflict files found directly under `dir` and one level of subdirectories.
/// Syncthing names conflict files: `original.sync-conflict-YYYYMMDD-HHMMSS-DEVICEID.ext`
pub fn find_conflict_files(dir: &Path) -> Vec<PathBuf> {
    let mut conflicts = Vec::new();

    let Ok(top_entries) = std::fs::read_dir(dir) else {
        return conflicts;
    };

    for entry in top_entries.filter_map(|e| e.ok()) {
        let path = entry.path();
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if name.contains(".sync-conflict-") {
            conflicts.push(path.clone());
        }
        // Check one level deep — journal files live in YYYY/ subdirs
        if path.is_dir() {
            if let Ok(sub_entries) = std::fs::read_dir(&path) {
                for sub_entry in sub_entries.filter_map(|e| e.ok()) {
                    let sub_path = sub_entry.path();
                    let sub_name = sub_path.file_name().and_then(|n| n.to_str()).unwrap_or("");
                    if sub_name.contains(".sync-conflict-") {
                        conflicts.push(sub_path);
                    }
                }
            }
        }
    }

    conflicts
}

/// Given a Syncthing conflict file path, return the inferred original file path.
///
/// Example: `foo.sync-conflict-20260324-123456-DEVID.journal` → `foo.journal`
pub fn original_of_conflict(conflict: &Path) -> Option<PathBuf> {
    let name = conflict.file_name()?.to_str()?;
    let ext  = conflict.extension()?.to_str()?;

    // Find ".sync-conflict-" and take everything before it as the stem
    let pos = name.find(".sync-conflict-")?;
    let stem = &name[..pos];

    let original_name = format!("{stem}.{ext}");
    Some(conflict.parent()?.join(original_name))
}
