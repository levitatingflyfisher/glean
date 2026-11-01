//! Write glean's made-up test data into the repo.
//!
//!     cargo run -p glean-fixture-gen
//!
//! Run from anywhere: paths resolve from this crate's own folder.

use std::path::Path;

fn main() -> std::io::Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    for (rel, text) in glean_fixture_gen::generate() {
        let path = root.join(&rel);
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        std::fs::write(&path, text)?;
        println!("wrote {rel}");
    }

    let js_path = root.join(glean_fixture_gen::VIEWER_JS);
    let js = std::fs::read_to_string(&js_path)?;
    let spliced = glean_fixture_gen::splice_viewer_sample(&js).ok_or_else(|| {
        std::io::Error::other(format!(
            "{}: the generated-sample markers are missing",
            glean_fixture_gen::VIEWER_JS
        ))
    })?;
    std::fs::write(&js_path, spliced)?;
    println!("wrote the sample block in {}", glean_fixture_gen::VIEWER_JS);
    Ok(())
}
