use crate::{dto::ImportPreviewDto, state::AppState};
use std::path::{Component, Path, PathBuf};
use tauri::{Manager, State};

type R<T> = Result<T, String>;
fn e<E: std::fmt::Display>(err: E) -> String { err.to_string() }

/// The fixed journal directory on Android (`<app_data_dir>/journal/`),
/// created if missing. `open_saved_store` opens it on a phone.
pub fn journal_dir(app: &tauri::AppHandle) -> R<PathBuf> {
    let journal_dir = app.path().app_data_dir().map_err(e)?.join("journal");
    std::fs::create_dir_all(&journal_dir).map_err(e)?;
    Ok(journal_dir)
}

/// Preview the file the user shared to Glean through the Android share sheet,
/// if there is one. MainActivity.kt copies the file into the app cache and
/// writes its path to a marker file; this reads and removes the marker. The
/// page never sees or names the path. None when nothing was shared.
#[tauri::command]
pub fn import_shared_file(app: tauri::AppHandle, state: State<'_, AppState>) -> R<Option<ImportPreviewDto>> {
    let cache_dir = app.path().app_cache_dir().map_err(e)?;
    let pending = cache_dir.join("pending_share.txt");
    if !pending.exists() {
        return Ok(None);
    }
    let path = std::fs::read_to_string(&pending).map_err(e)?;
    let _ = std::fs::remove_file(&pending);
    let path = shared_file_in_cache(&cache_dir, Path::new(path.trim()))?;
    crate::commands::preview_statement(path, &state).map(Some)
}

/// The shared file's real path, if it truly sits in `<cache>/shared/`.
///
/// The marker's path comes from MainActivity.kt, which names the copy itself,
/// but the check does not trust that: another app on the phone chooses the
/// shared file's display name (the "Dirty Stream" pattern). A name holding
/// `/`, `\` or `..` is refused, and both paths are canonicalized before the
/// prefix test, because `Path::starts_with` compares components and lets
/// `<cache>/shared/../../files/x` or a symlink out of the cache through.
fn shared_file_in_cache(cache_dir: &Path, path: &Path) -> R<PathBuf> {
    let refuse = || "A shared file must sit in the app cache".to_string();
    let name = path.file_name().and_then(|n| n.to_str()).ok_or_else(refuse)?;
    if name.contains(['/', '\\']) || name.contains("..") {
        return Err(refuse());
    }
    if path.components().any(|c| matches!(c, Component::ParentDir | Component::CurDir)) {
        return Err(refuse());
    }
    let shared = cache_dir.join("shared").canonicalize().map_err(|_| refuse())?;
    let real = path.canonicalize().map_err(|_| refuse())?;
    if real.parent() != Some(shared.as_path()) || !real.is_file() {
        return Err(refuse());
    }
    Ok(real)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A fresh cache folder with `shared/` and a sibling `files/` in it.
    fn cache(tag: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("glean-share-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let cache = root.join("cache");
        std::fs::create_dir_all(cache.join("shared")).unwrap();
        std::fs::create_dir_all(root.join("files")).unwrap();
        std::fs::write(root.join("files/x"), "journal").unwrap();
        cache
    }

    #[test]
    fn a_file_in_shared_is_accepted() {
        let cache = cache("ok");
        let file = cache.join("shared/1b2c.csv");
        std::fs::write(&file, "date,amount").unwrap();
        assert!(shared_file_in_cache(&cache, &file).is_ok());
        std::fs::remove_dir_all(cache.parent().unwrap()).unwrap();
    }

    #[test]
    fn a_path_climbing_out_of_the_cache_is_refused() {
        let cache = cache("climb");
        let hostile = cache.join("shared/../../files/x");
        assert!(hostile.exists(), "the test path must reach a real file");
        assert!(shared_file_in_cache(&cache, &hostile).is_err());
        std::fs::remove_dir_all(cache.parent().unwrap()).unwrap();
    }

    #[test]
    fn a_hostile_name_is_refused() {
        let cache = cache("name");
        for name in ["..", "a\\..\\..\\files\\x", "..journal"] {
            let path = cache.join("shared").join(name);
            assert!(shared_file_in_cache(&cache, &path).is_err(), "{name} should be refused");
        }
        std::fs::remove_dir_all(cache.parent().unwrap()).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn a_link_out_of_the_cache_is_refused() {
        let cache = cache("link");
        let link = cache.join("shared/link.csv");
        std::os::unix::fs::symlink(cache.parent().unwrap().join("files/x"), &link).unwrap();
        assert!(shared_file_in_cache(&cache, &link).is_err());
        std::fs::remove_dir_all(cache.parent().unwrap()).unwrap();
    }
}
