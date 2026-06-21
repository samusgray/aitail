pub mod feed;
pub mod sidebar;
pub mod theme;

use crate::app::AppState;
use crate::ui::sidebar::compact_tokens;
use ratatui::{
    layout::{Constraint, Layout},
    text::{Line, Span},
    widgets::Paragraph,
    Frame,
};
use std::time::SystemTime;

/// Top-level render: full two-pane layout + status bar.
pub fn render(f: &mut Frame, app: &AppState, now: SystemTime) {
    let th = theme::theme(app.theme_idx);
    let full_area = f.area();

    // Paint the whole frame with the theme background first, so light themes
    // render light and gaps between panes carry the theme colour.
    f.render_widget(
        ratatui::widgets::Block::default().style(th.bg_style()),
        full_area,
    );

    // Vertical split: main content + 1-line status bar
    let [main_area, status_area] =
        Layout::vertical([Constraint::Min(0), Constraint::Length(1)]).areas(full_area);

    // Horizontal split: sidebar (34 cols) + feed pane
    let [sidebar_area, feed_area] =
        Layout::horizontal([Constraint::Length(34), Constraint::Min(0)]).areas(main_area);

    sidebar::render(f, app, sidebar_area, now);
    feed::render(f, app, feed_area);

    // ── status bar ───────────────────────────────────────────────────────────
    // Only advertise keys that are actually handled in `AppState::on_key`.
    let left_str = format!(
        " ↑↓ select  ⏎ focus  j/k scroll  a filter  t theme · {} ",
        th.name
    );

    let cost_val = app
        .focused_model
        .as_deref()
        .map(|m| crate::pricing::cost(app.tokens_in, app.tokens_out, m))
        .unwrap_or(0.0);
    let pct_str = app
        .context_pct
        .map(|p| p.to_string())
        .unwrap_or_else(|| "--".to_string());
    let right_str = format!(
        " tokens ↑{}  ↓{}  ctx {pct_str}%  ~${cost_val:.2} ",
        compact_tokens(app.tokens_in),
        compact_tokens(app.tokens_out),
    );

    let avail = status_area.width as usize;
    let used = left_str.chars().count() + right_str.chars().count();
    let gap = " ".repeat(avail.saturating_sub(used));

    let status_line = Line::from(vec![
        Span::styled(left_str, th.dim_style()),
        Span::raw(gap),
        Span::styled(right_str, th.dim_style()),
    ]);
    f.render_widget(
        Paragraph::new(vec![status_line]).style(th.base_style()),
        status_area,
    );
}

// ── smoke tests ───────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::{AppState, Filter};
    use crate::event::{Annotation, Event, Record, Source};
    use crate::sources::SessionMeta;
    use ratatui::backend::TestBackend;
    use ratatui::Terminal;
    use std::path::PathBuf;
    use std::time::{Duration, SystemTime};

    fn make_meta(id: &str) -> SessionMeta {
        SessionMeta {
            id: id.to_string(),
            source: Source::Claude,
            path: PathBuf::from("/tmp/x"),
            cwd: "/tmp".into(),
            last_modified: SystemTime::now() - Duration::from_secs(5),
            size: 1,
            model: Some("claude-sonnet-4-5".to_string()),
            tokens_in: 1_000,
            tokens_out: 200,
            cost: 0.01,
            context_pct: None,
            project: None,
            live: false,
            cwd_exists: true,
        }
    }

    /// Flatten the TestBackend buffer into a single string (all rows concatenated).
    fn buf_str(terminal: &Terminal<TestBackend>) -> String {
        let buf = terminal.backend().buffer();
        let area = buf.area;
        let mut out = String::new();
        for y in 0..area.height {
            for x in 0..area.width {
                out.push_str(buf[(x, y)].symbol());
            }
        }
        out
    }

    // ── test 1 ───────────────────────────────────────────────────────────────

    #[test]
    fn renders_sidebar_entry_and_error_badge() {
        let mut app = AppState::new();
        let now = SystemTime::now();
        app.filter = Filter::All;
        app.sessions = vec![make_meta("api-gateway")];
        app.focused = Some("api-gateway".to_string());
        app.focused_source = Some(Source::Claude);

        let mut rec = Record::new(
            "api-gateway".into(),
            None,
            Event::ToolResult {
                id: "t1".into(),
                ok: false,
                summary: "failed".into(),
                detail: "some error detail".into(),
            },
        );
        rec.annotations.push(Annotation::Error);
        app.feed.push(rec);

        let backend = TestBackend::new(120, 40);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal.draw(|f| render(f, &app, now)).unwrap();
        let content = buf_str(&terminal);

        assert!(content.contains("api-gateway"), "sidebar must show session name");
        assert!(content.contains("SESSIONS"), "sidebar must show header");
        assert!(content.contains("ERR"), "feed must show ERR badge");
    }

    #[test]
    fn daylight_theme_paints_light_background() {
        let mut app = AppState::new();
        app.theme_idx = 1; // daylight
        let backend = TestBackend::new(80, 20);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal.draw(|f| render(f, &app, SystemTime::now())).unwrap();
        let buf = terminal.backend().buffer();
        // Every cell should carry the theme background, not the terminal default.
        let light = theme::theme(1).bg;
        assert_eq!(buf[(0, 0)].bg, light, "top-left cell must use the theme bg");
        assert_eq!(
            buf[(40, 10)].bg,
            light,
            "interior cell must use the theme bg"
        );
    }

    // ── test 2 ───────────────────────────────────────────────────────────────

    #[test]
    fn renders_spike_badge() {
        let mut app = AppState::new();
        let now = SystemTime::now();
        app.filter = Filter::All;
        app.sessions = vec![make_meta("test-session")];
        app.focused = Some("test-session".to_string());
        app.focused_source = Some(Source::Claude);

        let mut rec = Record::new(
            "test-session".into(),
            None,
            Event::Thinking {
                text: "deep reasoning".into(),
            },
        );
        rec.annotations.push(Annotation::TokenSpike { tokens: 11_200 });
        app.feed.push(rec);

        let backend = TestBackend::new(120, 40);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal.draw(|f| render(f, &app, now)).unwrap();
        let content = buf_str(&terminal);

        assert!(
            content.contains("⚡"),
            "feed must show token-spike badge ⚡; got: {content:?}",
        );
        assert!(
            content.contains("11.2k"),
            "feed must show token-spike count 11.2k; got: {content:?}",
        );
    }

    // ── test 3 ───────────────────────────────────────────────────────────────

    #[test]
    fn renders_empty_state_when_focused_and_no_feed() {
        let mut app = AppState::new();
        let now = SystemTime::now();
        app.filter = Filter::All;
        app.sessions = vec![make_meta("my-session")];
        app.focused = Some("my-session".to_string());
        app.focused_source = Some(Source::Claude);
        // app.feed is intentionally empty

        let backend = TestBackend::new(120, 40);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal.draw(|f| render(f, &app, now)).unwrap();
        let content = buf_str(&terminal);

        assert!(
            content.contains("waiting for first event"),
            "focused empty feed must show empty-state message",
        );
    }

    // ── test: unknown record ─────────────────────────────────────────────────

    #[test]
    fn renders_unknown_record() {
        let mut app = AppState::new();
        let now = SystemTime::now();
        app.filter = Filter::All;
        app.sessions = vec![make_meta("u-session")];
        app.focused = Some("u-session".to_string());
        app.focused_source = Some(Source::Claude);

        app.feed.push(Record::new(
            "u-session".into(),
            None,
            Event::Unknown { raw_type: "weird-type".into() },
        ));

        let backend = TestBackend::new(120, 40);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal.draw(|f| render(f, &app, now)).unwrap();
        let content = buf_str(&terminal);

        assert!(
            content.contains("weird-type"),
            "feed must render Unknown record as a dim one-liner; got: {content:?}",
        );
    }

    // ── test 4 ───────────────────────────────────────────────────────────────

    #[test]
    fn status_bar_shows_tokens_and_theme() {
        let mut app = AppState::new();
        let now = SystemTime::now();
        app.filter = Filter::All;
        app.sessions = vec![make_meta("s1")];
        app.tokens_in = 48_200;
        app.tokens_out = 0;
        // theme_idx = 0 → "midnight"

        let backend = TestBackend::new(120, 40);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal.draw(|f| render(f, &app, now)).unwrap();
        let content = buf_str(&terminal);

        assert!(
            content.contains("48.2k"),
            "status bar must show compact token count 48.2k",
        );
        assert!(
            content.contains("midnight"),
            "status bar must show theme name midnight",
        );
    }
}
