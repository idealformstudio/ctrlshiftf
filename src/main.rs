mod app;
mod blame;
mod changes;
mod clipboard;
mod edit;
mod editor;
mod find;
mod highlight;
mod palette;
mod picture;
mod render;
mod search;
mod tree;
mod ui;

use std::io::{Stdout, stdout};
use std::path::PathBuf;
use std::process::Command;
use std::time::Duration;

use anyhow::{Context, Result};
use clap::Parser;
use ratatui::Terminal;
use ratatui::backend::CrosstermBackend;
use ratatui::crossterm::cursor::{Hide, MoveTo, Show};
use ratatui::crossterm::event::{
    self, DisableBracketedPaste, DisableMouseCapture, EnableBracketedPaste, EnableMouseCapture, Event, KeyEventKind,
    KeyboardEnhancementFlags,
    PopKeyboardEnhancementFlags, PushKeyboardEnhancementFlags,
};
use ratatui::crossterm::execute;
use ratatui::crossterm::terminal::{
    BeginSynchronizedUpdate, Clear, ClearType, EndSynchronizedUpdate, EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode,
    supports_keyboard_enhancement,
};

/// Browse a folder as a tree, search its files like Ctrl+Shift+F, and open
/// the editor ($VISUAL, $EDITOR, else micro) at the line.
#[derive(Parser)]
#[command(version, about)]
struct Args {
    /// Folder to explore [default: the current one]
    path: Option<PathBuf>,
    /// Start in search mode with this text
    #[arg(short, long, value_name = "TEXT")]
    search: Option<String>,
}

type Term = Terminal<CrosstermBackend<Stdout>>;

fn main() {
    if let Err(e) = csf() {
        eprintln!("csf: {e:#}");
        std::process::exit(1);
    }
}

fn csf() -> Result<()> {
    let args = Args::parse();
    let root = args.path.unwrap_or_else(|| PathBuf::from("."));
    let root = root.canonicalize().with_context(|| format!("cannot open {}", root.display()))?;
    anyhow::ensure!(root.is_dir(), "{} is not a folder", root.display());
    let mut app = app::App::new(root);
    if let Some(text) = args.search {
        app.splash = false;
        app.start_search(Some(text));
    }
    let enhanced = enter()?;
    let mut terminal = Terminal::new(CrosstermBackend::new(stdout()))?;
    let result = run(&mut terminal, &mut app, enhanced);
    leave(enhanced);
    result
}

/// Raw mode, alternate screen, mouse. Where the terminal can, ask it to tell
/// Ctrl+Shift+F apart from Ctrl+F (the kitty keyboard protocol).
fn enter() -> Result<bool> {
    enable_raw_mode()?;
    let enhanced = supports_keyboard_enhancement().unwrap_or(false);
    execute!(stdout(), EnterAlternateScreen, EnableMouseCapture, EnableBracketedPaste, Hide)?;
    if enhanced {
        execute!(stdout(), PushKeyboardEnhancementFlags(KeyboardEnhancementFlags::DISAMBIGUATE_ESCAPE_CODES))?;
    }
    Ok(enhanced)
}

fn leave(enhanced: bool) {
    if enhanced {
        let _ = execute!(stdout(), PopKeyboardEnhancementFlags);
    }
    let _ = execute!(stdout(), DisableBracketedPaste, DisableMouseCapture, Show, LeaveAlternateScreen);
    let _ = disable_raw_mode();
}

/// Hand the terminal to the editor and take it back afterwards.
fn with_terminal_released<T>(terminal: &mut Term, enhanced: bool, f: impl FnOnce() -> T) -> Result<T> {
    if enhanced {
        let _ = execute!(stdout(), PopKeyboardEnhancementFlags);
    }
    let _ = execute!(stdout(), DisableBracketedPaste, DisableMouseCapture, Clear(ClearType::All), MoveTo(0, 0), Show);
    let _ = disable_raw_mode();
    let out = f();
    let _ = enable_raw_mode();
    let _ = execute!(stdout(), EnterAlternateScreen, EnableMouseCapture, EnableBracketedPaste, Hide);
    if enhanced {
        let _ = execute!(stdout(), PushKeyboardEnhancementFlags(KeyboardEnhancementFlags::DISAMBIGUATE_ESCAPE_CODES));
    }
    terminal.clear()?;
    Ok(out)
}

fn run(terminal: &mut Term, app: &mut app::App, enhanced: bool) -> Result<()> {
    loop {
        app.poll();
        // One frame at a time on the glass, where the terminal can.
        execute!(stdout(), BeginSynchronizedUpdate)?;
        terminal.draw(|f| ui::draw(f, app))?;
        execute!(stdout(), EndSynchronizedUpdate)?;
        // Poll often while results stream in, rarely when idle.
        let wait = Duration::from_millis(if app.searching { 30 } else { 500 });
        if !event::poll(wait)? {
            continue;
        }
        // A turn of the wheel is many events at once: take all that are
        // waiting, then draw once. Keys are drawn one by one: what a key
        // means can depend on the frame before it.
        let mut action = app::Action::None;
        loop {
            let wheel = match event::read()? {
                Event::Key(k) if k.kind != KeyEventKind::Release => {
                    action = app.key(k);
                    false
                }
                Event::Mouse(m) => {
                    action = app.mouse(m);
                    matches!(m.kind, event::MouseEventKind::ScrollUp | event::MouseEventKind::ScrollDown)
                }
                Event::Paste(text) => {
                    app.paste(&text);
                    false
                }
                _ => false,
            };
            if !wheel || !matches!(action, app::Action::None) || !event::poll(Duration::ZERO)? {
                break;
            }
        }
        match action {
            app::Action::None => {}
            app::Action::Quit => return Ok(()),
            app::Action::Open(target) => {
                if let Err(e) = with_terminal_released(terminal, enhanced, || editor::open(&target))? {
                    app.message = Some(format!("{e:#}"));
                }
                app.forget_files();
            }
            app::Action::Shell => {
                let root = app.root.clone();
                let shell = std::env::var("SHELL").unwrap_or_else(|_| "sh".into());
                let status = with_terminal_released(terminal, enhanced, || {
                    println!("csf: a shell in {}. exit or Ctrl+D goes back to csf.", root.display());
                    Command::new(&shell).current_dir(&root).env("CSF_SHELL", "1").status()
                })?;
                if status.is_err() {
                    app.message = Some(format!("could not start {shell}"));
                }
                app.forget_files();
            }
            app::Action::Git => {
                let root = app.root.clone();
                let status = with_terminal_released(terminal, enhanced, || {
                    Command::new("ggd").current_dir(&root).env("GGD_FROM_CSF", "1").status()
                })?;
                // ggd says which pane to come back to: 3 tree, 4 search.
                match status.map(|s| s.code()) {
                    Err(_) => app.message = Some("ggd is not installed: cargo install gitgraphd".into()),
                    Ok(Some(3)) => app.show_tree(),
                    Ok(Some(4)) => app.show_search(),
                    Ok(Some(0)) | Ok(None) => {}
                    Ok(Some(_)) => app.message = Some("ggd could not open here (not a git repository?)".into()),
                }
                app.forget_files();
            }
        }
    }
}
