pub mod app;
mod palette;
pub mod screens;

use crossterm::{
    execute,
    terminal::{disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen},
};
use ratatui::{backend::CrosstermBackend, Terminal};
use std::{io, path::PathBuf};

/// RAII guard that restores terminal state on drop, even on panic.
struct TerminalGuard;

impl Drop for TerminalGuard {
    fn drop(&mut self) {
        let _ = disable_raw_mode();
        let _ = execute!(io::stdout(), LeaveAlternateScreen);
        let _ = crossterm::execute!(io::stdout(), crossterm::cursor::Show);
    }
}

pub fn run(store: glean_core::store::GleanStore, dir: PathBuf) -> anyhow::Result<()> {
    enable_raw_mode()?;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen)?;
    let _guard = TerminalGuard;
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;

    let mut app = app::App::new(store, dir)?;
    
    // NOTE: no explicit cleanup here — _guard handles it on all exit paths
    run_loop(&mut terminal, &mut app)
}

fn run_loop<B: ratatui::backend::Backend>(
    terminal: &mut Terminal<B>,
    app: &mut app::App,
) -> anyhow::Result<()> {
    use crossterm::event::{self, Event, KeyEventKind};
    use std::time::Duration;

    // While idle, look for changes made elsewhere (the desktop app, `glean
    // undo`) every couple of seconds — a cheap fingerprint, rebuilt only when
    // something moved.
    let mut last_check = std::time::Instant::now();
    loop {
        terminal.draw(|f| app.render(f))?;
        if last_check.elapsed() >= Duration::from_secs(2) {
            last_check = std::time::Instant::now();
            app.refresh_if_stale()?;
        }
        if event::poll(Duration::from_millis(100))? {
            if let Event::Key(key) = event::read()? {
                // Windows delivers press *and* release for every key; acting on
                // both runs each command twice. Release is the one to drop —
                // Repeat is a held key, which should still move the cursor.
                if key.kind != KeyEventKind::Release && app.handle_key(key)? {
                    break;
                }
            }
        }
    }
    Ok(())
}
