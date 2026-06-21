mod demo;
mod event;
mod sources;
mod pricing;
mod registry;
mod highlight;
mod liveness;
mod tailer;
mod app;
mod ui;

use clap::Parser;

/// Tail and visualize Claude Code and Codex agent logs in real time.
#[derive(Parser, Debug)]
#[command(name = "aitail", version)]
pub struct Args {
    /// Seconds since last write for a session to count as "active".
    #[arg(long, default_value_t = 14_400)]
    pub active_window_secs: u64,

    /// Run with fake, looping, realtime demo data instead of real logs.
    #[arg(long)]
    pub demo: bool,
}

use crate::app::{Action, AppState};
use crate::sources::claude::ClaudeAdapter;
use crate::sources::codex::CodexAdapter;
use crate::sources::Adapter;
use crossterm::event::{self as ct_event, Event as CEvent, KeyEventKind};
use crossterm::terminal::{disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen};
use crossterm::execute;
use ratatui::backend::CrosstermBackend;
use ratatui::Terminal;
use std::io::stdout;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

fn build_adapters() -> Vec<Box<dyn Adapter>> {
    vec![Box::new(ClaudeAdapter), Box::new(CodexAdapter)]
}

/// Restores the terminal to a sane state on drop — including during a panic.
struct TerminalGuard;
impl TerminalGuard {
    fn enter() -> anyhow::Result<Self> {
        enable_raw_mode()?;
        execute!(stdout(), EnterAlternateScreen)?;
        Ok(TerminalGuard)
    }
}
impl Drop for TerminalGuard {
    fn drop(&mut self) {
        let _ = disable_raw_mode();
        let _ = execute!(stdout(), LeaveAlternateScreen);
    }
}

fn main() -> anyhow::Result<()> {
    let args = Args::parse();

    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let _ = disable_raw_mode();
        let _ = execute!(stdout(), LeaveAlternateScreen);
        default_hook(info);
    }));

    let _guard = TerminalGuard::enter()?;
    let mut terminal = Terminal::new(CrosstermBackend::new(stdout()))?;

    // Real log sources, or synthetic demo data behind the same channels.
    let (sessions_rx, cmd_tx, tail_rx) = if args.demo {
        let (cmd_tx, tail_rx) = demo::spawn_tailer();
        (demo::spawn_registry(), cmd_tx, tail_rx)
    } else {
        let adapters = Arc::new(build_adapters());
        let sessions_rx = registry::spawn(adapters.clone());
        let (cmd_tx, tail_rx) = tailer::spawn(adapters);
        (sessions_rx, cmd_tx, tail_rx)
    };

    let mut app = AppState::new();
    app.active_window = Duration::from_secs(args.active_window_secs);

    loop {
        let now = SystemTime::now();
        while let Ok(sessions) = sessions_rx.try_recv() {
            app.update_sessions(sessions, now);
        }
        while let Ok(ev) = tail_rx.try_recv() {
            app.ingest(ev);
        }

        terminal.draw(|f| ui::render(f, &app, now))?;

        if ct_event::poll(Duration::from_millis(100))? {
            if let CEvent::Key(key) = ct_event::read()? {
                if key.kind == KeyEventKind::Press {
                    match app.on_key(key.code, now) {
                        Action::Quit => break,
                        Action::Focus(meta) => {
                            app.focused_model = meta.model.clone();
                            app.focused_source = Some(meta.source);
                            let _ = cmd_tx.send(tailer::TailCmd::Focus(meta));
                        }
                        Action::None => {}
                    }
                }
            }
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parses_default_active_window() {
        let args = Args::parse_from(["aitail"]);
        assert_eq!(args.active_window_secs, 14_400);
    }
    #[test]
    fn parses_custom_active_window() {
        let args = Args::parse_from(["aitail", "--active-window-secs", "60"]);
        assert_eq!(args.active_window_secs, 60);
    }
    #[test]
    fn demo_flag_defaults_off_and_parses() {
        assert!(!Args::parse_from(["aitail"]).demo);
        assert!(Args::parse_from(["aitail", "--demo"]).demo);
    }
}
