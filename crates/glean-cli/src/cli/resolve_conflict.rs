use anyhow::{bail, Context, Result};
use glean_core::store::{original_of_conflict, DirState, GleanStore};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

/// Which copy survives a Syncthing conflict, stated up front instead of typed
/// at a prompt.
///
/// Report `t·F5`: this is the surface's only file-destroying command, and it
/// had no way to say what you meant except a single keystroke on stdin. A
/// script needs a way to be explicit; `--keep` is it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum Keep {
    /// Keep the original file; archive the conflict copy.
    Original,
    /// Replace the original with the conflict copy; archive the original.
    Conflict,
}

/// The journal folder the conflict copy belongs to: `--dir` when the copy
/// lives under it, else the nearest ancestor of the copy that holds a glean
/// journal (the startup warning prints a bare `glean resolve-conflict <path>`,
/// which must work from any directory). Found without loading the journals —
/// a conflict copy is often exactly the file that will not parse.
fn journal_dir_for(dir: &Path, conflict_path: &Path) -> Result<PathBuf> {
    let conflict = conflict_path.canonicalize().unwrap_or_else(|_| conflict_path.to_path_buf());
    if let Ok(d) = dir.canonicalize() {
        if conflict.starts_with(&d) && GleanStore::probe_dir(&d) == DirState::Ready {
            return Ok(d);
        }
    }
    for ancestor in conflict.ancestors().skip(1).take(3) {
        if GleanStore::probe_dir(ancestor) == DirState::Ready {
            return Ok(ancestor.to_path_buf());
        }
    }
    bail!(
        "Could not find the glean journal folder that {} belongs to — \
         pass --dir <the folder holding glean.toml>.",
        conflict_path.display()
    )
}

pub fn run(dir: &Path, conflict_path: PathBuf, keep: Option<Keep>) -> Result<()> {
    if !conflict_path.exists() {
        bail!("File not found: {}", conflict_path.display());
    }

    let file_name = conflict_path.file_name().and_then(|n| n.to_str()).unwrap_or("");
    if !file_name.contains(".sync-conflict-") {
        bail!(
            "'{}' does not appear to be a Syncthing conflict file (expected '.sync-conflict-' in filename).",
            conflict_path.display()
        );
    }

    let original_path = original_of_conflict(&conflict_path)
        .context("Could not determine original file path from conflict filename")?;

    // Keeping an original that is not there would delete the only copy.
    if !original_path.exists() && keep == Some(Keep::Original) {
        bail!(
            "The original {} is missing, so keeping it would delete the only copy.\n\
             Use --keep conflict to restore the original from the conflict copy.",
            original_path.display()
        );
    }

    let choice = match keep {
        Some(k) => k,
        None => match prompt_for_choice(&conflict_path, &original_path)? {
            Some(k) => k,
            None => {
                println!("Aborted. Both files unchanged.");
                return Ok(());
            }
        },
    };

    // Nothing is deleted: the copy that loses is archived under
    // .glean/conflicts/, and the whole act is one `glean undo` (WP-03).
    let journal_dir = journal_dir_for(dir, &conflict_path)?;
    let archived =
        GleanStore::resolve_conflict_in(&journal_dir, &conflict_path, choice == Keep::Conflict)?;
    match choice {
        Keep::Original => println!("Kept the original; the conflict copy is out of the way."),
        Keep::Conflict => println!("Conflict applied; it replaced the original."),
    }
    if let Some(path) = archived {
        println!("Archived the other copy at {}", path.display());
    }
    eprintln!("`glean undo` puts both files back as they were.");
    Ok(())
}

/// Show the conflict, ask, and read one answer. `Ok(None)` is an abort.
///
/// Report `t·F5`: `printf 'u\n' | glean resolve-conflict <file>` used to
/// replace a journal and delete the only other copy of it, exit 0 — one byte
/// on a pipe destroyed a file, and the prompt it "answered" was never on
/// anyone's screen. Nothing is printed and nothing is destroyed unless there
/// is a person to read the diff and type the answer.
fn prompt_for_choice(
    conflict_path: &std::path::Path,
    original_path: &std::path::Path,
) -> Result<Option<Keep>> {
    super::confirm::require_tty("pass --keep <original|conflict>");

    println!("Syncthing conflict detected:");
    println!("  Conflict : {}", conflict_path.display());
    println!("  Original : {}", original_path.display());
    println!();

    let verdict = if original_path.exists() {
        classify_diff(
            std::process::Command::new("diff")
                .args(["-u"])
                .arg(original_path)
                .arg(conflict_path)
                .output(),
        )
    } else {
        DiffVerdict::Failed(format!("the original {} is missing", original_path.display()))
    };

    match &verdict {
        DiffVerdict::Identical => println!("(files are identical — safe to delete the conflict file)"),
        DiffVerdict::Differs(text) => println!("{text}"),
        DiffVerdict::Failed(why) => {
            println!("Could not compare the two files: {why}");
            println!("Only Abort is offered. Inspect both files by hand; then rerun with");
            println!("--keep original or --keep conflict (--keep conflict restores a missing original).");
        }
    }

    println!();
    if verdict.is_comparable() {
        print!("[k] Keep original (archive the copy)  [u] Use conflict (archive the original)  [a] Abort: ");
    } else {
        print!("[a] Abort: ");
    }
    io::stdout().flush()?;

    let mut choice = String::new();
    io::stdin().read_line(&mut choice)?;

    Ok(choice_from(&choice, &verdict))
}

/// What `diff -u original conflict` established.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum DiffVerdict {
    /// Exit 0: byte-identical.
    Identical,
    /// Exit 1: they differ; the unified diff.
    Differs(String),
    /// Exit 2+ (trouble), a signal, or `diff` could not run — including a
    /// missing original. Nothing is known about the files, so nothing may be
    /// deleted on the strength of it.
    Failed(String),
}

impl DiffVerdict {
    fn is_comparable(&self) -> bool {
        !matches!(self, DiffVerdict::Failed(_))
    }
}

/// Read diff's exit status, not its stdout. Empty stdout used to mean
/// "identical — safe to delete", but `diff` on a missing file also prints
/// nothing on stdout (the complaint is on stderr, exit 2), so a vanished
/// original read as identical to the copy about to be deleted.
pub(crate) fn classify_diff(out: io::Result<std::process::Output>) -> DiffVerdict {
    match out {
        Err(e) => DiffVerdict::Failed(format!("could not run `diff` ({e}); install it to compare")),
        Ok(o) => match o.status.code() {
            Some(0) => DiffVerdict::Identical,
            Some(1) => DiffVerdict::Differs(String::from_utf8_lossy(&o.stdout).into_owned()),
            code => {
                let err = String::from_utf8_lossy(&o.stderr).trim().to_string();
                let code = code.map_or("a signal".to_string(), |c| format!("exit {c}"));
                DiffVerdict::Failed(if err.is_empty() { format!("diff failed ({code})") } else { format!("{err} ({code})") })
            }
        },
    }
}

/// The answer, given what is known. When the comparison failed only Abort
/// exists, whatever was typed.
pub(crate) fn choice_from(answer: &str, verdict: &DiffVerdict) -> Option<Keep> {
    if !verdict.is_comparable() {
        return None;
    }
    match answer.trim().to_lowercase().as_str() {
        "k" => Some(Keep::Original),
        "u" => Some(Keep::Conflict),
        _ => None,
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::process::ExitStatusExt;
    use std::process::{ExitStatus, Output};

    fn out(code: i32, stdout: &str, stderr: &str) -> io::Result<Output> {
        Ok(Output {
            status: ExitStatus::from_raw(code << 8),
            stdout: stdout.as_bytes().to_vec(),
            stderr: stderr.as_bytes().to_vec(),
        })
    }

    #[test]
    fn exit_0_is_identical_and_exit_1_differs() {
        assert_eq!(classify_diff(out(0, "", "")), DiffVerdict::Identical);
        assert_eq!(classify_diff(out(1, "-a\n+b\n", "")), DiffVerdict::Differs("-a\n+b\n".into()));
    }

    #[test]
    fn empty_stdout_with_exit_2_is_a_failure_not_identical() {
        // The bug: a missing original gives empty stdout and read as identical.
        let v = classify_diff(out(2, "", "diff: x.journal: No such file or directory"));
        match &v {
            DiffVerdict::Failed(why) => assert!(why.contains("No such file"), "{why}"),
            other => panic!("expected Failed, got {other:?}"),
        }
        assert_eq!(choice_from("k", &v), None, "only Abort after a failed compare");
        assert_eq!(choice_from("u", &v), None);
    }

    #[test]
    fn diff_not_installed_is_a_failure() {
        let v = classify_diff(Err(io::Error::new(io::ErrorKind::NotFound, "no diff")));
        assert!(matches!(v, DiffVerdict::Failed(_)));
        assert_eq!(choice_from("k", &v), None);
    }

    #[test]
    fn a_real_missing_original_is_a_failure() {
        let dir = tempfile::tempdir().unwrap();
        let copy = dir.path().join("x.sync-conflict-1.journal");
        std::fs::write(&copy, "x").unwrap();
        let v = classify_diff(
            std::process::Command::new("diff").arg("-u").arg(dir.path().join("x.journal")).arg(&copy).output(),
        );
        assert!(matches!(v, DiffVerdict::Failed(_)), "{v:?}");
    }

    #[test]
    fn answers_map_when_the_compare_worked() {
        assert_eq!(choice_from("k\n", &DiffVerdict::Identical), Some(Keep::Original));
        assert_eq!(choice_from("U", &DiffVerdict::Differs(String::new())), Some(Keep::Conflict));
        assert_eq!(choice_from("a", &DiffVerdict::Identical), None);
    }
}
