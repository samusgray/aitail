use crate::app::{AppState, Filter};
use crate::pricing::short_model;
use crate::sources::SessionMeta;
use crate::ui::theme::Theme;
use ratatui::{
    layout::{Constraint, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Block, BorderType, Paragraph},
    Frame,
};
use std::time::SystemTime;

// ── helpers ──────────────────────────────────────────────────────────────────

/// Format a token count as a compact string: `1.2k`, `3.4M`, etc.
pub fn compact_tokens(n: u64) -> String {
    if n >= 1_000_000 {
        format!("{:.1}M", n as f64 / 1_000_000.0)
    } else if n >= 1_000 {
        format!("{:.1}k", n as f64 / 1_000.0)
    } else {
        format!("{n}")
    }
}

/// Human-readable elapsed time: `now`, `4s`, `16m`, `2h`.
pub fn reltime(now: SystemTime, modified: SystemTime) -> String {
    let secs = now.duration_since(modified).unwrap_or_default().as_secs();
    if secs < 5 {
        "now".to_string()
    } else if secs < 60 {
        format!("{secs}s")
    } else if secs < 3600 {
        format!("{}m", secs / 60)
    } else {
        format!("{}h", secs / 3600)
    }
}

/// True when the session was modified less than 60 s ago.
fn is_live(now: SystemTime, meta: &SessionMeta) -> bool {
    now.duration_since(meta.last_modified)
        .map(|d| d.as_secs() < 60)
        .unwrap_or(true)
}

// ── rendering ────────────────────────────────────────────────────────────────

/// Build the two display lines for a single sidebar session row.
fn session_lines(
    meta: &SessionMeta,
    selected: bool,
    live: bool,
    now: SystemTime,
    theme: &Theme,
    width: u16,
) -> Vec<Line<'static>> {
    let dot: &'static str = if live { "●" } else { "○" };
    let dot_base = if live { theme.accent_style() } else { theme.dim_style() };
    let rt = reltime(now, meta.last_modified);
    let name = meta.id.clone();

    // ── line 1 ── [▌/space][dot][ ][name][pad][rt]
    // visible width: 1 (prefix) + 1 (dot) + 1 (space) + name.len() + rt.len()
    let name_chars = name.chars().count();
    let rt_chars = rt.chars().count();
    let fixed = 1 + 1 + 1 + name_chars + rt_chars;
    let pad = " ".repeat((width as usize).saturating_sub(fixed));
    let rt_padded = format!("{pad}{rt}");

    let line1 = if selected {
        let bg = theme.selection_bg;
        let dot_style = Style::default().fg(dot_base.fg.unwrap()).bg(bg);
        Line::from(vec![
            Span::styled("▌", theme.accent_style()),
            Span::styled(dot, dot_style),
            Span::styled(" ", Style::default().bg(bg)),
            Span::styled(
                name.clone(),
                Style::default()
                    .fg(theme.fg)
                    .add_modifier(Modifier::BOLD)
                    .bg(bg),
            ),
            Span::styled(rt_padded, Style::default().fg(theme.dim).bg(bg)),
        ])
    } else {
        Line::from(vec![
            Span::raw(" "),
            Span::styled(dot, dot_base),
            Span::raw(" "),
            Span::styled(name.clone(), Style::default().fg(theme.fg).add_modifier(Modifier::BOLD)),
            Span::styled(rt_padded, theme.dim_style()),
        ])
    };

    // ── line 2 ── "  short_model · tokens · $cost" (dim)
    let model_str = meta
        .model
        .as_deref()
        .map(short_model)
        .unwrap_or_else(|| "—".to_string());
    let tok = compact_tokens(meta.tokens_in + meta.tokens_out);
    let cost_str = format!("${:.2}", meta.cost);
    let meta_text = format!("  {model_str} · {tok} · {cost_str}");

    let line2 = if selected {
        Line::from(Span::styled(
            meta_text,
            Style::default().fg(theme.dim).bg(theme.selection_bg),
        ))
    } else {
        Line::from(Span::styled(meta_text, theme.dim_style()))
    };

    vec![line1, line2]
}

/// Render the sidebar into `area`.
pub fn render(f: &mut Frame, app: &AppState, area: Rect, now: SystemTime) {
    let theme = super::theme::theme(app.theme_idx);

    let block = Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(theme.border_style());
    let inner = block.inner(area);
    f.render_widget(block, area);

    let width = inner.width;
    let visible = app.visible(now);
    let n = visible.len();
    let live_count = visible.iter().filter(|s| is_live(now, s)).count();

    // split inner: scrollable content + 1-line footer
    let [content_area, footer_area] = Layout::vertical([
        Constraint::Min(1),
        Constraint::Length(1),
    ])
    .areas(inner);

    // ── header ───────────────────────────────────────────────────────────────
    let header = format!("SESSIONS · {n} SESSIONS");
    let mut lines: Vec<Line<'static>> = vec![Line::from(Span::styled(header, theme.dim_style()))];

    // ── session rows ──────────────────────────────────────────────────────────
    for (i, meta) in visible.iter().enumerate() {
        let selected = i == app.selected;
        let live = is_live(now, meta);
        lines.extend(session_lines(meta, selected, live, now, theme, width));
    }

    f.render_widget(Paragraph::new(lines), content_area);

    // ── footer ───────────────────────────────────────────────────────────────
    let filter_str = if app.filter == Filter::All { "all" } else { "active" };
    let left = format!("[a] {filter_str}");
    let right = format!("{live_count} ● live");
    let gap_len = (width as usize).saturating_sub(left.chars().count() + right.chars().count());
    let gap = " ".repeat(gap_len);

    let footer_line = Line::from(vec![
        Span::styled(left, theme.dim_style()),
        Span::raw(gap),
        Span::styled(right, theme.accent_style()),
    ]);
    f.render_widget(Paragraph::new(vec![footer_line]), footer_area);
}
