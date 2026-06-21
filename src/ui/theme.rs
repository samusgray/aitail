use ratatui::style::{Color, Modifier, Style};

pub const THEME_COUNT: usize = 2;

pub struct Theme {
    pub name: &'static str,
    pub fg: Color,
    pub dim: Color,
    pub accent: Color,
    pub user: Color,
    pub assistant: Color,
    pub thinking: Color,
    pub tool: Color,
    pub ok: Color,
    pub error: Color,
    pub spike: Color,
    pub border: Color,
    pub border_focus: Color,
    pub selection_bg: Color,
}

impl Theme {
    /// Normal foreground text.
    pub fn normal_style(&self) -> Style {
        Style::default().fg(self.fg)
    }
    /// Dimmed / secondary text.
    pub fn dim_style(&self) -> Style {
        Style::default().fg(self.dim)
    }
    /// Accent colour (bright green in midnight).
    pub fn accent_style(&self) -> Style {
        Style::default().fg(self.accent)
    }
    /// Accent + bold.
    pub fn accent_bold_style(&self) -> Style {
        Style::default().fg(self.accent).add_modifier(Modifier::BOLD)
    }
    /// Normal bold.
    pub fn bold_style(&self) -> Style {
        Style::default().fg(self.fg).add_modifier(Modifier::BOLD)
    }
    /// User message glyph / label.
    pub fn user_style(&self) -> Style {
        Style::default().fg(self.user)
    }
    /// Assistant glyph / label.
    pub fn assistant_style(&self) -> Style {
        Style::default().fg(self.assistant)
    }
    /// Thinking label (non-italic).
    pub fn thinking_label_style(&self) -> Style {
        Style::default().fg(self.thinking)
    }
    /// Thinking body (italic).
    pub fn thinking_body_style(&self) -> Style {
        Style::default().fg(self.thinking).add_modifier(Modifier::ITALIC)
    }
    /// Tool glyph / label.
    pub fn tool_style(&self) -> Style {
        Style::default().fg(self.tool)
    }
    /// OK / success.
    pub fn ok_style(&self) -> Style {
        Style::default().fg(self.ok)
    }
    /// Error text.
    pub fn error_style(&self) -> Style {
        Style::default().fg(self.error)
    }
    /// Token-spike badge.
    pub fn spike_style(&self) -> Style {
        Style::default().fg(self.spike)
    }
    /// Dim border.
    pub fn border_style(&self) -> Style {
        Style::default().fg(self.border)
    }
    /// Focused / accent border.
    pub fn border_focus_style(&self) -> Style {
        Style::default().fg(self.border_focus)
    }
    /// Selection background.
    pub fn selection_style(&self) -> Style {
        Style::default().bg(self.selection_bg)
    }
    /// Unselected session name (bold, normal fg).
    pub fn name_style(&self) -> Style {
        Style::default().fg(self.fg).add_modifier(Modifier::BOLD)
    }
    /// Selected session name (bold, normal fg, selection_bg).
    pub fn selected_name_style(&self) -> Style {
        Style::default()
            .fg(self.fg)
            .add_modifier(Modifier::BOLD)
            .bg(self.selection_bg)
    }
    /// Selected secondary / dim text (dim fg, selection_bg).
    pub fn selected_dim_style(&self) -> Style {
        Style::default().fg(self.dim).bg(self.selection_bg)
    }
    /// Selected status dot: accent if live, dim otherwise; selection_bg.
    pub fn selected_dot_style(&self, live: bool) -> Style {
        let fg = if live { self.accent } else { self.dim };
        Style::default().fg(fg).bg(self.selection_bg)
    }
}

pub const THEMES: [Theme; THEME_COUNT] = [
    // ── midnight ──────────────────────────────────────────────────────────────
    Theme {
        name: "midnight",
        fg: Color::Rgb(220, 220, 220),
        dim: Color::Rgb(100, 100, 100),
        accent: Color::Rgb(80, 200, 120),      // bright green
        user: Color::Rgb(80, 150, 230),         // blue
        assistant: Color::Rgb(80, 200, 120),    // same as accent
        thinking: Color::Rgb(220, 180, 80),     // yellow
        tool: Color::Rgb(220, 180, 80),         // yellow
        ok: Color::Rgb(80, 200, 120),           // green
        error: Color::Rgb(230, 70, 70),         // red
        spike: Color::Rgb(220, 180, 80),        // yellow
        border: Color::Rgb(60, 60, 60),         // dark gray
        border_focus: Color::Rgb(80, 200, 120), // bright green
        selection_bg: Color::Rgb(20, 60, 30),   // faint green
    },
    // ── dawn ──────────────────────────────────────────────────────────────────
    Theme {
        name: "dawn",
        fg: Color::Rgb(50, 30, 20),
        dim: Color::Rgb(150, 120, 100),
        accent: Color::Rgb(180, 80, 40),        // orange-red
        user: Color::Rgb(60, 100, 180),         // blue
        assistant: Color::Rgb(180, 80, 40),     // orange
        thinking: Color::Rgb(160, 100, 20),     // amber
        tool: Color::Rgb(160, 100, 20),         // amber
        ok: Color::Rgb(60, 140, 60),            // green
        error: Color::Rgb(200, 40, 40),         // red
        spike: Color::Rgb(180, 140, 20),        // gold
        border: Color::Rgb(180, 160, 140),      // warm gray
        border_focus: Color::Rgb(180, 80, 40),  // orange
        selection_bg: Color::Rgb(240, 220, 200), // faint peach
    },
];

/// Return the theme for `idx`, wrapping with modulo.
pub fn theme(idx: usize) -> &'static Theme {
    &THEMES[idx % THEME_COUNT]
}
