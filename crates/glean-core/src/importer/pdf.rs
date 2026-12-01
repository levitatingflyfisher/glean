use crate::error::{GleanError, Result};
use std::ffi::OsString;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::mpsc;
use std::time::Duration;

/// Returns true if the file has a `.pdf` extension (case-insensitive).
pub fn is_pdf_path(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| e.eq_ignore_ascii_case("pdf"))
        .unwrap_or(false)
}

/// Cross-platform lookup of `pdftotext` on `PATH` (`GL-08`).
/// Replaces Unix-only `Command::new("which")`.
pub fn find_pdftotext_on_path() -> Option<PathBuf> {
    let path_var = std::env::var_os("PATH")?;
    let candidates: &[&str] = if cfg!(windows) {
        &["pdftotext.exe", "pdftotext.cmd", "pdftotext.bat", "pdftotext"]
    } else {
        &["pdftotext"]
    };
    for dir in std::env::split_paths(&path_var) {
        for name in candidates {
            let full = dir.join(name);
            if is_executable_file(&full) {
                return Some(full);
            }
        }
    }
    None
}

fn is_executable_file(path: &Path) -> bool {
    let Ok(meta) = std::fs::metadata(path) else {
        return false;
    };
    if !meta.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        meta.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        true
    }
}

/// Returns true if `pdftotext` is available on PATH.
pub fn is_pdftotext_available() -> bool {
    find_pdftotext_on_path().is_some()
}

/// Narrow port for PDF text extraction (`GL-08`).
pub trait PdfTextExtractor: Send + Sync {
    fn is_available(&self) -> bool;
    fn extract_text(&self, path: &Path) -> Result<String>;
}

/// Default adapter backed by the external `pdftotext` binary on `PATH`.
#[derive(Debug, Default, Clone, Copy)]
pub struct ExternalPdfToText;

impl PdfTextExtractor for ExternalPdfToText {
    fn is_available(&self) -> bool {
        is_pdftotext_available()
    }

    fn extract_text(&self, path: &Path) -> Result<String> {
        extract_pdf_text(path)
    }
}

/// How long `pdftotext` may run before glean gives up on the file.
pub const PDFTOTEXT_TIMEOUT: Duration = Duration::from_secs(30);

/// The `pdftotext` arguments for one file. `--` ends the options, so a file
/// whose name starts with `-` is read as a file and never as a flag.
pub fn pdftotext_args(path: &Path) -> Vec<OsString> {
    vec!["-layout".into(), "--".into(), path.as_os_str().to_owned(), "-".into()]
}

/// Shell out to `pdftotext -layout -- <path> -` and return stdout as a String.
pub fn extract_pdf_text(path: &Path) -> Result<String> {
    let program = find_pdftotext_on_path().unwrap_or_else(|| PathBuf::from("pdftotext"));
    let mut cmd = Command::new(program);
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

/// Run `cmd` to completion using a dedicated waiter thread + channel timeout
/// (zero sleep-polling), killing the child immediately if `timeout` elapses.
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

    let pid = child.id();
    let (tx, rx) = mpsc::channel();
    let waiter = std::thread::spawn(move || {
        let res = child.wait();
        let _ = tx.send(res);
    });

    match rx.recv_timeout(timeout) {
        Ok(Ok(status)) => {
            let _ = waiter.join();
            Ok(Output {
                status,
                stdout: out.join().unwrap_or_default(),
                stderr: err.join().unwrap_or_default(),
            })
        }
        Ok(Err(io_err)) => {
            let _ = waiter.join();
            Err(GleanError::IoError(io_err))
        }
        Err(mpsc::RecvTimeoutError::Timeout) | Err(mpsc::RecvTimeoutError::Disconnected) => {
            terminate_pid(pid);
            let _ = waiter.join();
            Err(GleanError::CsvError(format!(
                "{program} timed out after {} seconds",
                timeout.as_secs_f32()
            )))
        }
    }
}

#[cfg(unix)]
fn terminate_pid(pid: u32) {
    let _ = Command::new("kill")
        .args(["-9", &pid.to_string()])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

#[cfg(windows)]
fn terminate_pid(pid: u32) {
    let _ = Command::new("taskkill")
        .args(["/PID", &pid.to_string(), "/F"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

#[cfg(not(any(unix, windows)))]
fn terminate_pid(_pid: u32) {}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::time::Instant;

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
