//! The committed test data must be exactly what the generator writes, and the
//! generator must write the same thing on every run.

use glean_fixture_gen::{generate, splice_viewer_sample, viewer_sample_block, MARK, VIEWER_JS};
use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

#[test]
fn output_is_the_same_on_every_run() {
    assert_eq!(generate(), generate());
    assert_eq!(viewer_sample_block(), viewer_sample_block());
}

#[test]
fn committed_files_match_the_generator() {
    for (rel, want) in generate() {
        let got = std::fs::read_to_string(root().join(&rel))
            .unwrap_or_else(|e| panic!("{rel}: {e} (run `cargo run -p glean-fixture-gen`)"));
        assert!(got == want, "{rel} differs from the generator; run `cargo run -p glean-fixture-gen`");
    }
}

#[test]
fn viewer_sample_matches_the_generator() {
    let js = std::fs::read_to_string(root().join(VIEWER_JS)).unwrap();
    let spliced = splice_viewer_sample(&js).expect("generated-sample markers in app.js");
    assert!(spliced == js, "{VIEWER_JS} sample differs; run `cargo run -p glean-fixture-gen`");
}

#[test]
fn every_file_that_allows_a_comment_says_it_is_made_up() {
    for (rel, text) in generate() {
        let first = text.lines().next().unwrap_or("");
        if rel.ends_with(".journal") {
            assert_eq!(first, format!("; {MARK}"), "{rel}");
        } else if rel.ends_with(".toml") {
            assert_eq!(first, format!("# {MARK}"), "{rel}");
        } else if rel.ends_with(".txt") {
            assert_eq!(first, MARK, "{rel}");
        } else if rel.ends_with(".md") {
            assert!(text.contains(MARK), "{rel}");
        } else {
            assert!(rel.ends_with(".csv"), "{rel}: unexpected kind of file");
        }
    }
}

#[test]
fn every_csv_folder_has_the_note() {
    let all = generate();
    for (rel, _) in all.iter().filter(|(r, _)| r.ends_with(".csv")) {
        let dir = Path::new(rel).parent().unwrap().parent().unwrap();
        let note = dir.join("README.md");
        assert!(
            all.iter().any(|(r, _)| Path::new(r) == note),
            "{rel}: no README.md note above it"
        );
    }
}

#[test]
fn every_viewer_sample_posting_names_its_amount() {
    // An account name run into its amount reads as one token, and the
    // journal parser would take the posting as an elided (auto-balanced) one.
    let block = viewer_sample_block();
    let journal = block.split('`').nth(1).unwrap();
    for line in journal.lines().filter(|l| l.starts_with("    ")) {
        let parts: Vec<&str> = line.split_whitespace().collect();
        assert_eq!(parts.len(), 2, "posting without a separate amount: {line:?}");
        assert!(parts[1].contains('$'), "{line:?}");
    }
}
