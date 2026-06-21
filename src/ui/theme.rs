use ratatui::style::{Color, Modifier, Style};

pub const THEME_COUNT: usize = 2;

pub struct Theme {
    pub name: &'static str,
    pub bg: Color,
    pub fg: Color,
    pub dim: Color,
    pub accent: Color,
    pub user: Color,
    pub assistant: Color,
    pub thinking: Color,
    pub tool: Color,
    pub error: Color,
    pub spike: Color,
    pub border: Color,
    pub border_focus: Color,
    pub selection_bg: Color,
}

impl Theme {
    /// Base style (theme fg on theme bg). Applied to every Paragraph/Block so
    /// unstyled spans and gaps inherit the theme background — this is what makes
    /// a light theme actually render light instead of showing the terminal bg.
    pub fn base_style(&self) -> Style {
        Style::default().fg(self.fg).bg(self.bg)
    }
    /// Just the theme background (for filling areas / block interiors).
    pub fn bg_style(&self) -> Style {
        Style::default().bg(self.bg)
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
    // ── midnight (dark, default) ────────────────────────────────────────────────
    Theme {
        name: "midnight",
        bg: Color::Rgb(16, 18, 20),             // near-black
        fg: Color::Rgb(220, 220, 220),
        dim: Color::Rgb(110, 115, 120),
        accent: Color::Rgb(80, 200, 120),       // bright green
        user: Color::Rgb(90, 160, 240),         // blue
        assistant: Color::Rgb(80, 200, 120),    // same as accent
        thinking: Color::Rgb(220, 180, 80),     // yellow
        tool: Color::Rgb(220, 180, 80),         // yellow
        error: Color::Rgb(230, 70, 70),         // red
        spike: Color::Rgb(220, 180, 80),        // yellow
        border: Color::Rgb(60, 60, 60),         // dark gray
        border_focus: Color::Rgb(80, 200, 120), // bright green
        selection_bg: Color::Rgb(24, 64, 38),   // faint green
    },
    // ── daylight (light) ────────────────────────────────────────────────────────
    Theme {
        name: "daylight",
        bg: Color::Rgb(250, 249, 246),          // warm white
        fg: Color::Rgb(38, 40, 44),             // near-black ink
        dim: Color::Rgb(140, 142, 148),         // gray
        accent: Color::Rgb(22, 128, 70),        // deep green (readable on white)
        user: Color::Rgb(36, 90, 200),          // blue
        assistant: Color::Rgb(22, 128, 70),     // green
        thinking: Color::Rgb(150, 100, 16),     // amber/brown
        tool: Color::Rgb(150, 100, 16),         // amber/brown
        error: Color::Rgb(196, 40, 40),         // red
        spike: Color::Rgb(166, 110, 8),         // gold
        border: Color::Rgb(206, 204, 198),      // light gray
        border_focus: Color::Rgb(22, 128, 70),  // green
        selection_bg: Color::Rgb(214, 236, 222), // faint green tint
    },
];

/// Return the theme for `idx`, wrapping with modulo.
pub fn theme(idx: usize) -> &'static Theme {
    &THEMES[idx % THEME_COUNT]
}
