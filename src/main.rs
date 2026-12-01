mod app;
mod editor;
mod fs_ops;
mod input;
mod tree;
mod ui;

use anyhow::Result;
use crossterm::{
    cursor::Show,
    event::{DisableMouseCapture, EnableMouseCapture},
    execute,
    terminal::{disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen},
};
use ratatui::{backend::CrosstermBackend, Terminal};
use std::{io, path::PathBuf};

/// Guarantees the terminal returns to its normal state no matter what: if
/// something fails in between (mounting the app, reading the root directory,
/// a panic...), this guard's `Drop` still runs and keeps the user's terminal
/// from being left broken (no echo, alternate screen) after an unexpected
/// exit. Previously, a `?` that cut out of `main` before the manual cleanup
/// at the end left the terminal in that state.
struct TerminalGuard;

impl TerminalGuard {
    fn new() -> Result<Self> {
        enable_raw_mode()?;
        // If this second step fails, the guard never gets constructed and
        // its Drop wouldn't run — so if anything goes wrong here, we undo
        // the raw mode by hand before propagating the error.
        if let Err(e) = execute!(io::stdout(), EnterAlternateScreen, EnableMouseCapture) {
            let _ = execute!(io::stdout(), LeaveAlternateScreen);
            let _ = disable_raw_mode();
            return Err(e.into());
        }
        Ok(Self)
    }
}

impl Drop for TerminalGuard {
    fn drop(&mut self) {
        // In a Drop you can't propagate errors, and we're closing anyway at
        // this point: the most reasonable thing is to try and continue; there
        // is no better "error handling" possible.
        let _ = disable_raw_mode();
        let _ = execute!(
            io::stdout(),
            DisableMouseCapture,
            LeaveAlternateScreen,
            Show
        );
    }
}

fn main() -> Result<()> {
    let mut args = std::env::args_os().skip(1);
    let start_path = args.next().map(PathBuf::from);
    if args.next().is_some() {
        anyhow::bail!("usage: axyscode [FILE_OR_DIRECTORY]");
    }
    if start_path
        .as_ref()
        .is_some_and(|path| path == "--help" || path == "-h")
    {
        println!("axyscode [FILE_OR_DIRECTORY]\n\nOpen the current directory, a directory, or a text file in axysCode.");
        return Ok(());
    }
    if start_path
        .as_ref()
        .is_some_and(|path| path == "--version" || path == "-V")
    {
        println!("axyscode {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    let (root, initial_file) = match start_path {
        None => (std::env::current_dir()?, None),
        Some(path) => {
            let metadata = std::fs::metadata(&path)?;
            if metadata.is_dir() {
                (std::fs::canonicalize(path)?, None)
            } else {
                let path = std::fs::canonicalize(path)?;
                let parent = path
                    .parent()
                    .filter(|parent| !parent.as_os_str().is_empty())
                    .unwrap_or_else(|| std::path::Path::new("."));
                (std::fs::canonicalize(parent)?, Some(path))
            }
        }
    };
    let _guard = TerminalGuard::new()?;

    let backend = CrosstermBackend::new(io::stdout());
    let mut terminal = Terminal::new(backend)?;

    let mut app = app::App::new(root)?;
    if let Some(path) = initial_file {
        app.editor.open_file(path)?;
        app.focus = app::Focus::Editor;
    }

    // `_guard` is destroyed when leaving this function by any path
    // (success, error via `?`, or panic), restoring the terminal always.
    app.run(&mut terminal)
}
