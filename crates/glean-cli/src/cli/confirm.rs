//! The one way a CLI command asks a person a question.
//!
//! clig: a prompt is only for a person. Off a terminal there is nobody to
//! answer, and reading a pipe as "no" (or worse, as "yes") hides that. Every
//! interactive command refuses the same way — the same words on stderr, the
//! same exit status — and names the flag a script uses instead.

use anyhow::Result;
use std::io::{self, IsTerminal, Write};

/// Exit status for a refusal to prompt: usage-shaped (the caller left out a
/// flag), not a failure of the command itself.
pub const EXIT_REFUSED: i32 = 2;

/// Exit with [`EXIT_REFUSED`] unless stdin is a terminal. `hint` says what a
/// script should do instead, e.g. "pass --yes".
pub fn require_tty(hint: &str) {
    if !io::stdin().is_terminal() {
        eprintln!("refusing to prompt: stdin is not a terminal — {hint}");
        std::process::exit(EXIT_REFUSED);
    }
}

/// Ask a yes/no question on stderr (the preview on stdout is the product; the
/// question is commentary). `yes` answers it without asking; off a terminal
/// without `yes`, refuse via [`require_tty`].
pub fn confirm(question: &str, yes: bool) -> Result<bool> {
    if yes {
        return Ok(true);
    }
    require_tty("pass --yes");
    eprint!("{question} [y/N] ");
    io::stderr().flush()?;
    let mut input = String::new();
    io::stdin().read_line(&mut input)?;
    Ok(input.trim().eq_ignore_ascii_case("y"))
}
