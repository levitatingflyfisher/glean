use crate::error::{GleanError, Result};
use std::ffi::OsString;
use std::io::Read;
use std::path::Path;
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

/// Returns true if the file has a `.pdf` extension (case-insensitive).
pub fn is_pdf_path(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| e.eq_ignore_ascii_case("pdf"))
        .unwrap_or(false)
}

/// Returns true if `pdftotext` is available on PATH.
pub fn is_pdftotext_available() -> bool {
    std::process::Command::new("which")
        .arg("pdftotext")
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

/// How long `pdftotext` may run before glean gives up on the file. A real
/// statement converts in well under a second; a hostile PDF crafted to make
/// the converter spin must not hang the import (security row J5).
pub const PDFTOTEXT_TIMEOUT: Duration = Duration::from_secs(30);

/// The `pdftotext` arguments for one file. `--` ends the options, so a file
/// whose name starts with `-` is read as a file and never as a flag.
pub fn pdftotext_args(path: &Path) -> Vec<OsString> {
    vec!["-layout".into(), "--".into(), path.as_os_str().to_owned(), "-".into()]
}

/// Shell out to `pdftotext -layout -- <path> -` and return stdout as a String.
/// The `-layout` flag preserves column alignment, which is essential for
/// parsing fixed-width bank statement tables.
pub fn extract_pdf_text(path: &Path) -> Result<String> {
    let mut cmd = Command::new("pdftotext");
    cmd.args(pdftotext_args(path));
    let output = run_with_timeout(cmd, PDFTOTEXT_TIMEOUT)?;

    if !output.status.success() {
        return Err(GleanError::CsvError(format!(
            "pdftotext failed (exit {}): {}",
            output.status,
            String::from_utf8_lossy(&output.stderr),
        )));
    }

    String::from_utf8(output.stdout)
        .map_err(|e| GleanError::CsvError(format!("pdftotext output is not valid UTF-8: {}", e)))
}

/// Run `cmd` to completion, or kill it once `timeout` has passed.
///
/// Stdout and stderr are drained on their own threads, so a child that
/// writes more than a pipe buffer cannot block on a full pipe while we wait.
fn run_with_timeout(mut cmd: Command, timeout: Duration) -> Result<Output> {
    let program = cmd.get_program().to_string_lossy().to_string();
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| GleanError::IoError(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            format!("{program} not found or failed to launch: {e}"),
        )))?;

    let drain = |pipe: Option<Box<dyn Read + Send>>| {
        std::thread::spawn(move || {
            let mut buf = Vec::new();
            if let Some(mut p) = pipe {
                let _ = p.read_to_end(&mut buf);
            }
            buf
        })
    };
    let out = drain(child.stdout.take().map(|p| Box::new(p) as Box<dyn Read + Send>));
    let err = drain(child.stderr.take().map(|p| Box::new(p) as Box<dyn Read + Send>));

    let deadline = Instant::now() + timeout;
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            return Err(GleanError::CsvError(format!(
                "{program} timed out after {} seconds",
                timeout.as_secs_f32()
            )));
        }
        std::thread::sleep(Duration::from_millis(20));
    };

    Ok(Output {
        status,
        stdout: out.join().unwrap_or_default(),
        stderr: err.join().unwrap_or_default(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn is_pdf_path_detects_pdf_extension() {
        assert!(is_pdf_path(&PathBuf::from("statement.pdf")));
        assert!(is_pdf_path(&PathBuf::from("STATEMENT.PDF")));
        assert!(!is_pdf_path(&PathBuf::from("statement.csv")));
        assert!(!is_pdf_path(&PathBuf::from("no_extension")));
    }

    #[test]
    fn is_pdftotext_available_does_not_panic() {
        // Just verify we get a bool without panicking.
        let _ = is_pdftotext_available();
    }

    #[test]
    fn file_name_comes_after_end_of_options() {
        // A statement named like a flag must reach pdftotext as a file name.
        let args = pdftotext_args(Path::new("-opw=x.pdf"));
        assert_eq!(args, ["-layout", "--", "-opw=x.pdf", "-"].map(OsString::from));
    }

    #[cfg(unix)]
    #[test]
    fn a_hung_converter_is_killed_at_the_timeout() {
        let mut cmd = Command::new("sleep");
        cmd.arg("5");
        let started = Instant::now();
        let err = run_with_timeout(cmd, Duration::from_millis(200)).unwrap_err();
        assert!(err.to_string().contains("timed out"), "got: {err}");
        assert!(started.elapsed() < Duration::from_secs(4), "must not wait for the child");
    }

    #[cfg(unix)]
    #[test]
    fn a_quick_command_returns_its_output() {
        let mut cmd = Command::new("echo");
        cmd.arg("statement text");
        let out = run_with_timeout(cmd, Duration::from_secs(5)).unwrap();
        assert!(out.status.success());
        assert_eq!(String::from_utf8_lossy(&out.stdout), "statement text\n");
    }
}
