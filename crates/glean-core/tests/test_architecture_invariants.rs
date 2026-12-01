//! Architecture invariants promoted from prose to executable Rust tests.

use std::fs;
use std::path::{Path, PathBuf};

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .expect("crates/glean-core sits two levels under workspace root")
        .to_path_buf()
}

#[test]
fn agents_md_stays_compact_and_clean() {
    let path = repo_root().join("AGENTS.md");
    let text = fs::read_to_string(&path).expect("AGENTS.md must exist at repo root");
    let bytes = text.len();
    assert!(
        bytes <= 8192,
        "AGENTS.md is {bytes} bytes (cap 8192). Move deep reference tables into docs/ behind a 1-line link."
    );
    assert!(
        !text.contains('\u{2014}'),
        "AGENTS.md contains Unicode em-dash U+2014; use plain punctuation instead."
    );
}

#[test]
fn no_sqlite_or_wasm_shadow_crate_reintroduced() {
    let root = repo_root();

    assert!(
        !root.join("crates/glean-core-wasm").exists(),
        "crates/glean-core-wasm must not exist: crates/glean-wasm compiles the canonical pure-Rust crates/glean-domain directly."
    );

    let manifests = [
        root.join("Cargo.toml"),
        root.join("crates/glean-domain/Cargo.toml"),
        root.join("crates/glean-core/Cargo.toml"),
        root.join("crates/glean-cli/Cargo.toml"),
        root.join("crates/glean-wasm/Cargo.toml"),
        root.join("crates/glean-app/src-tauri/Cargo.toml"),
    ];
    for manifest in manifests {
        let content = fs::read_to_string(&manifest)
            .unwrap_or_else(|e| panic!("failed to read {}: {e}", manifest.display()));
        assert!(
            !content.contains("rusqlite"),
            "{} must not depend on rusqlite: Glean uses the pure-Rust in-memory LedgerIndex over plain-text .journal files.",
            manifest.display()
        );
    }
}

#[test]
fn no_packed_ledger_parallel_index() {
    let domain_src = repo_root().join("crates/glean-domain/src");
    let core_src = repo_root().join("crates/glean-core/src");
    for dir in [domain_src, core_src] {
        visit_rs_files(&dir, &mut |path| {
            let content = fs::read_to_string(path).unwrap_or_default();
            assert!(
                !content.contains("struct PackedLedger"),
                "{} re-introduced PackedLedger: use the single typed in-memory LedgerIndex in crates/glean-domain/src/index.rs.",
                path.display()
            );
        });
    }
}

fn visit_rs_files(dir: &Path, cb: &mut impl FnMut(&Path)) {
    if let Ok(entries) = fs::read_dir(dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                visit_rs_files(&path, cb);
            } else if path.extension().and_then(|s| s.to_str()) == Some("rs") {
                cb(&path);
            }
        }
    }
}
