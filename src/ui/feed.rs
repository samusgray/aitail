use crate::app::AppState;
use crate::event::{Annotation, Event, Record, Source, truncate_detail, truncate_summary};
use crate::ui::sidebar::compact_tokens;
use crate::ui::theme::Theme;
use ratatui::{
    layout::{Alignment, Constraint, Layout, Rect},
    text::{Line, Span},
    widgets::{Block, BorderType, Paragraph},
    Frame,
};

// ── feed row builder ──────────────────────────────────────────────────────────

/// Build display lines for a single `Record`.  Returns an empty vec for
/// event kinds that should be invisible in the feed (Usage, SessionMeta, …).
pub fn feed_rows(rec: &Record, theme: &Theme) -> Vec<Line<'static>> {
    let has_error = rec
        .annotations
        .iter()
        .any(|a| matches!(a, Annotation::Error));
    let spike_tokens = rec.annotations.iter().find_map(|a| {
        if let Annotation::TokenSpike { tokens } = a {
            Some(*tokens)
        } else {
            None
        }
    });

    // Helper: append badge spans to a span vec.
    let push_spike = |spans: &mut Vec<Span<'static>>, tokens: u64| {
        spans.push(Span::raw(" "));
        spans.push(Span::styled(
            format!("⚡ {}", compact_tokens(tokens)),
            theme.spike_style(),
        ));
    };
    let push_err = |spans: &mut Vec<Span<'static>>| {
        spans.push(Span::raw(" "));
        spans.push(Span::styled("⚠ ERR", theme.error_style()));
    };

    match &rec.kind {
        // ── user ─────────────────────────────────────────────────────────────
        Event::UserMessage { text } => {
            let mut spans: Vec<Span<'static>> = vec![
                Span::styled("›", theme.user_style()),
                Span::raw(" "),
                Span::styled("you", theme.user_style()),
                Span::raw(" "),
                Span::raw(text.clone()),
            ];
            if has_error {
                push_err(&mut spans);
            }
            vec![Line::from(spans)]
        }

        // ── assistant ────────────────────────────────────────────────────────
        Event::Assistant { text, .. } => {
            let mut spans: Vec<Span<'static>> = vec![
                Span::styled("✦", theme.assistant_style()),
                Span::raw(" "),
                Span::styled("claude", theme.assistant_style()),
            ];
            if let Some(t) = spike_tokens {
                push_spike(&mut spans, t);
            }
            if has_error {
                push_err(&mut spans);
            }
            spans.push(Span::raw(" "));
            spans.push(Span::raw(text.clone()));
            vec![Line::from(spans)]
        }

        // ── thinking ─────────────────────────────────────────────────────────
        Event::Thinking { text } => {
            let mut spans: Vec<Span<'static>> = vec![
                Span::styled("✻", theme.thinking_label_style()),
                Span::raw(" "),
                Span::styled("thinking", theme.thinking_label_style()),
            ];
            if let Some(t) = spike_tokens {
                push_spike(&mut spans, t);
            }
            if has_error {
                push_err(&mut spans);
            }
            spans.push(Span::raw(" "));
            spans.push(Span::styled(text.clone(), theme.thinking_body_style()));
            vec![Line::from(spans)]
        }

        // ── tool call ────────────────────────────────────────────────────────
        Event::ToolCall { name, summary, .. } => {
            let summary_s = truncate_summary(summary, 60);
            let mut spans: Vec<Span<'static>> = vec![
                Span::styled("⚙", theme.tool_style()),
                Span::raw(" "),
                Span::styled(name.clone(), theme.tool_style()),
                Span::raw(" "),
                Span::styled(summary_s, theme.dim_style()),
            ];
            if has_error {
                push_err(&mut spans);
            }
            vec![Line::from(spans)]
        }

        // ── tool result ──────────────────────────────────────────────────────
        Event::ToolResult { ok, detail, .. } => {
            let is_err = !ok || has_error;
            let result_style = if is_err {
                theme.error_style()
            } else {
                theme.dim_style()
            };

            // Connector line + optional ERR badge
            let mut first_spans: Vec<Span<'static>> =
                vec![Span::styled("↳", theme.dim_style())];
            if is_err {
                push_err(&mut first_spans);
            }
            let mut lines = vec![Line::from(first_spans)];

            // Detail panel (indented)
            let truncated = truncate_detail(detail, 12, 2048);
            if !truncated.is_empty() {
                for line_text in truncated.lines() {
                    lines.push(Line::from(vec![
                        Span::raw("  "),
                        Span::styled(line_text.to_string(), result_style),
                    ]));
                }
            }
            lines
        }

        // ── unknown ──────────────────────────────────────────────────────────
        // Render forward-compat records as a dim one-liner so they stay visible.
        Event::Unknown { raw_type } => {
            vec![Line::from(vec![
                Span::styled("·", theme.dim_style()),
                Span::raw(" "),
                Span::styled(raw_type.clone(), theme.dim_style()),
            ])]
        }

        // ── skip ─────────────────────────────────────────────────────────────
        // Usage tokens live in the status bar; SessionMeta is internal.
        Event::Usage { .. } | Event::SessionMeta { .. } => vec![],
    }
}

/// Number of display lines a record occupies in the feed. Theme-independent
/// (styling never changes the line count), so used for scroll math in `app`.
pub fn record_line_count(rec: &Record) -> usize {
    feed_rows(rec, super::theme::theme(0)).len()
}

// ── pane renderer ─────────────────────────────────────────────────────────────

/// Render the feed pane into `area`.
pub fn render(f: &mut Frame, app: &AppState, area: Rect) {
    let theme = super::theme::theme(app.theme_idx);

    let is_focused = app.focused.is_some();
    let border_style = if is_focused {
        theme.border_focus_style()
    } else {
        theme.border_style()
    };

    let block = Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(border_style)
        .style(theme.bg_style());
    let inner = block.inner(area);
    f.render_widget(block, area);

    // Split: 1-line header + remaining content
    let [header_area, content_area] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Min(0),
    ])
    .areas(inner);

    // ── feed header ──────────────────────────────────────────────────────────
    if let Some(name) = &app.focused {
        let full_model = app.focused_model.as_deref().unwrap_or("unknown");
        let harness = match app.focused_source {
            Some(Source::Claude) => "claude-code",
            Some(Source::Codex) => "codex",
            None => "",
        };
        let header_line = Line::from(vec![
            Span::styled(name.clone(), theme.accent_bold_style()),
            Span::raw(" "),
            Span::styled(
                format!("{full_model} · {harness}"),
                theme.dim_style(),
            ),
        ]);
        f.render_widget(
            Paragraph::new(vec![header_line]).style(theme.base_style()),
            header_area,
        );
    }

    // ── feed content ─────────────────────────────────────────────────────────
    if is_focused && app.feed.is_empty() {
        // Empty state: vertically centred
        let name = app.focused.as_deref().unwrap_or("session");
        let line1 =
            Line::from(Span::styled("waiting for first event…", theme.dim_style()));
        let line2 = Line::from(Span::styled(
            format!("{name} just started · tailing session log"),
            theme.dim_style(),
        ));
        let padding = (content_area.height as usize).saturating_sub(2) / 2;
        let mut lines: Vec<Line<'static>> = (0..padding).map(|_| Line::raw("")).collect();
        lines.push(line1);
        lines.push(line2);
        f.render_widget(
            Paragraph::new(lines)
                .style(theme.base_style())
                .alignment(Alignment::Center),
            content_area,
        );
    } else if !app.feed.is_empty() {
        // Flatten every record into display lines. `app.scroll` is a line offset
        // (top visible line), so scrolling is responsive 1:1 with j/k.
        let mut all_lines: Vec<Line<'static>> = Vec::new();
        for rec in app.feed.iter() {
            all_lines.extend(feed_rows(rec, theme));
        }

        let h = content_area.height as usize;
        let total = all_lines.len();
        let max_start = total.saturating_sub(h);
        // Report the max scroll back to app state so key handling can clamp.
        app.max_scroll.set(max_start);

        let start = if app.follow {
            max_start
        } else {
            app.scroll.min(max_start)
        } as u16;

        f.render_widget(
            Paragraph::new(all_lines)
                .style(theme.base_style())
                .scroll((start, 0)),
            content_area,
        );
    }
    // else: not focused, empty feed → nothing to render in the content area
}
