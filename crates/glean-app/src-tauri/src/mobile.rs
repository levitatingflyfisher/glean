use crate::{commands::{consider_dir, PickedDir}, dto::ImportPreviewDto, state::AppState};
use std::path::{Component, Path, PathBuf};
use tauri::Manager;

type R<T> = Result<T, String>;
fn e<E: std::fmt::Display>(err: E) -> String { err.to_string() }

/// The fixed journal directory on Android (`<app_data_dir>/journal/`),
/// created if missing. `open_saved_store` opens a journal already there, as
/// every earlier version kept it.
pub fn journal_dir<RT: tauri::Runtime>(app: &tauri::AppHandle<RT>) -> R<PathBuf> {
    let journal_dir = app.path().app_data_dir().map_err(e)?.join("journal");
    std::fs::create_dir_all(&journal_dir).map_err(e)?;
    Ok(journal_dir)
}

// ── Where the journal lives on a phone ────────────────────────────────────────
//
// glean-core reads and writes journals with plain `std::fs`, so the folder has
// to be a real path. The Storage Access Framework's folder picker hands back a
// `content://` tree URI, not a path, and turning one into a path glean may
// write needs the "All files access" permission (MANAGE_EXTERNAL_STORAGE),
// which Google Play restricts. So the phone gets a choice of two real folders:
//
// - **private**: `<app_data_dir>/journal`, where glean has always kept it on
//   Android. Only glean can see it; uninstalling glean deletes it.
// - **Documents**: `<shared storage>/Documents/<name>`. Visible in the Files
//   app and kept after an uninstall. From Android 11 an app may create files
//   there by path without any permission — but it can only read back the files
//   it created itself, so files another app (a sync app) puts there, or files
//   left by an earlier install of glean, are invisible to it. On Android 9 and
//   10 it needs a storage permission glean does not ask for, which is why the
//   option is only offered once a write there has actually succeeded.

/// The two places a phone journal can live. `documents_dir` is the shared
/// Documents folder itself, present only when glean can write there.
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct JournalPlaces {
    pub private_dir:   String,
    pub documents_dir: Option<String>,
}

/// `<storage_root>/Documents/<name>`, where `name` must be one plain folder
/// name: no separators, not hidden, not `.`/`..`, at most 100 characters.
pub fn documents_journal_dir(storage_root: &Path, name: &str) -> Result<PathBuf, String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("Give the folder a name, for example glean.".into());
    }
    if name.chars().count() > 100 {
        return Err("That folder name is too long — keep it under 100 letters.".into());
    }
    if name.starts_with('.') || name.contains(['/', '\\', '\0']) {
        return Err(format!(
            "\"{name}\" can't be a folder name here. Use letters, numbers and spaces, \
             for example Family finances."
        ));
    }
    Ok(storage_root.join("Documents").join(name))
}

/// Can glean create files in `dir`? Creates `dir` if needed, writes a probe
/// file and removes it again.
pub fn probe_writable(dir: &Path) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(e)?;
    let probe = dir.join(".glean-write-check");
    std::fs::write(&probe, b"glean").map_err(e)?;
    std::fs::remove_file(&probe).map_err(e)?;
    Ok(())
}

/// The places on offer, given the private folder and the shared-storage root
/// (`None` when the platform has none).
pub fn journal_places(private_dir: &Path, storage_root: Option<&Path>) -> JournalPlaces {
    let documents_dir = storage_root
        .map(|root| root.join("Documents"))
        .filter(|docs| probe_writable(docs).is_ok())
        .map(|docs| docs.to_string_lossy().to_string());
    JournalPlaces { private_dir: private_dir.to_string_lossy().to_string(), documents_dir }
}

/// The places a phone journal can live (see `JournalPlaces`). Creates the
/// private folder; probes Documents with a real write.
#[tauri::command]
pub async fn get_mobile_journal_places(app: tauri::AppHandle) -> R<JournalPlaces> {
    tauri::async_runtime::spawn_blocking(move || {
        let private = journal_dir(&app)?;
        // On Android `home_dir` is the shared-storage root
        // (Environment.getExternalStorageDirectory).
        let root = app.path().home_dir().ok();
        Ok(journal_places(&private, root.as_deref()))
    })
    .await
    .map_err(e)?
}

/// Where on the phone the person chose to keep the journal.
#[derive(Debug, Clone, serde::Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum JournalPlace {
    /// glean's private folder.
    Private,
    /// `Documents/<name>` in shared storage; `name` is one plain folder name.
    Documents { name: String },
}

/// Take the phone's place choice as the folder in hand (the same slot the
/// desktop folder picker fills) and say what it holds. The page names a place
/// and, for Documents, one folder name; never a path. Validates the name;
/// creates nothing but the private folder.
#[tauri::command]
pub async fn choose_mobile_journal_dir(place: JournalPlace, app: tauri::AppHandle) -> R<PickedDir> {
    tauri::async_runtime::spawn_blocking(move || {
        let dir = match place {
            JournalPlace::Private => journal_dir(&app)?,
            JournalPlace::Documents { name } => {
                let root = app.path().home_dir().map_err(e)?;
                documents_journal_dir(&root, &name)?
            }
        };
        consider_dir(dir, app.state::<AppState>().inner())
    })
    .await
    .map_err(e)?
}

/// Enqueue a shared statement copied into `<cache>/shared/` by the Android
/// host bridge (`GL-08`). Takes only the bare cache filename token (never an
/// arbitrary path) and validates it stays inside `<cache>/shared/` before
/// accepting it into the managed in-process queue (no `pending_share.txt`
/// disk marker file).
#[tauri::command]
pub async fn submit_shared_file(shared_name: String, app: tauri::AppHandle) -> R<()> {
    tauri::async_runtime::spawn_blocking(move || {
        let name = shared_name.trim();
        if name.is_empty() || name.contains(['/', '\\']) || name.contains("..") {
            return Err("A shared file must sit in the app cache".to_string());
        }
        let cache_dir = app.path().app_cache_dir().map_err(e)?;
        let candidate = cache_dir.join("shared").join(name);
        let validated = shared_file_in_cache(&cache_dir, &candidate)?;
        app.state::<AppState>().enqueue_shared_path(validated)
    })
    .await
    .map_err(e)?
}

/// Preview the next file delivered through the Android share sheet via the
/// managed in-process `pending_shares` queue (`GL-08`). Returns `None` when
/// nothing is queued.
#[tauri::command]
pub async fn import_shared_file(app: tauri::AppHandle) -> R<Option<ImportPreviewDto>> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let Some(path) = state.pop_shared_path()? else {
            return Ok(None);
        };
        let cache_dir = app.path().app_cache_dir().map_err(e)?;
        let path = shared_file_in_cache(&cache_dir, &path)?;
        crate::commands::preview_statement(path, state.inner()).map(Some)
    })
    .await
    .map_err(e)?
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

    #[test]
    fn documents_folder_is_under_documents_with_the_given_name() {
        let p = documents_journal_dir(Path::new("/storage/emulated/0"), "glean").unwrap();
        assert_eq!(p, Path::new("/storage/emulated/0/Documents/glean"));
    }

    #[test]
    fn documents_folder_name_is_trimmed_and_may_have_spaces() {
        let p = documents_journal_dir(Path::new("/s"), "  Family finances ").unwrap();
        assert_eq!(p, Path::new("/s/Documents/Family finances"));
    }

    #[test]
    fn documents_folder_name_must_be_one_plain_folder() {
        for bad in ["", "   ", ".", "..", "a/b", "../x", "a\\b", ".hidden", "a\0b"] {
            assert!(documents_journal_dir(Path::new("/s"), bad).is_err(), "accepted {bad:?}");
        }
        let long = "x".repeat(101);
        assert!(documents_journal_dir(Path::new("/s"), &long).is_err());
    }

    #[test]
    fn writable_probe_passes_and_leaves_nothing_behind() {
        let tmp = tempfile::tempdir().unwrap();
        let docs = tmp.path().join("Documents");
        assert!(probe_writable(&docs).is_ok());
        assert!(docs.is_dir(), "the probe creates Documents if it is missing");
        assert_eq!(std::fs::read_dir(&docs).unwrap().count(), 0, "probe file left behind");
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

    #[cfg(unix)]
    #[test]
    fn writable_probe_fails_where_the_app_may_not_write() {
        // Android 9/10 without legacy storage: Documents is there but not ours to write.
        use std::os::unix::fs::PermissionsExt;
        let tmp = tempfile::tempdir().unwrap();
        let docs = tmp.path().join("Documents");
        std::fs::create_dir(&docs).unwrap();
        std::fs::set_permissions(&docs, std::fs::Permissions::from_mode(0o555)).unwrap();
        let denied = probe_writable(&docs);
        std::fs::set_permissions(&docs, std::fs::Permissions::from_mode(0o755)).unwrap();
        // root ignores mode bits; only assert when the denial is real.
        if std::fs::write(docs.join("x"), b"").is_err() { assert!(denied.is_err()); }
    }

    #[test]
    fn places_offer_documents_only_when_it_is_writable() {
        let tmp = tempfile::tempdir().unwrap();
        let places = journal_places(Path::new("/private/journal"), Some(tmp.path()));
        assert_eq!(places.private_dir, "/private/journal");
        assert_eq!(places.documents_dir.as_deref(),
                   Some(tmp.path().join("Documents").to_string_lossy().as_ref()));

        let none = journal_places(Path::new("/private/journal"), None);
        assert!(none.documents_dir.is_none());
    }
}
