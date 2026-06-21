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
    // ── midnight — GitHub Dark High Contrast (Primer) ───────────────────────────
    Theme {
        name: "midnight",
        bg: Color::Rgb(10, 12, 16),             // canvas.default   #0a0c10
        fg: Color::Rgb(240, 243, 246),          // fg.default       #f0f3f6
        dim: Color::Rgb(158, 167, 179),         // fg.muted         #9ea7b3
        accent: Color::Rgb(38, 205, 77),        // success.fg       #26cd4d
        user: Color::Rgb(113, 183, 255),        // accent.fg        #71b7ff
        assistant: Color::Rgb(38, 205, 77),     // success.fg       #26cd4d
        thinking: Color::Rgb(240, 183, 47),     // attention.fg     #f0b72f
        tool: Color::Rgb(240, 183, 47),         // attention.fg     #f0b72f
        error: Color::Rgb(255, 106, 105),       // danger.fg        #ff6a69
        spike: Color::Rgb(240, 183, 47),        // attention.fg     #f0b72f
        border: Color::Rgb(122, 130, 142),      // border.default   #7a828e
        border_focus: Color::Rgb(38, 205, 77),  // success.fg       #26cd4d
        selection_bg: Color::Rgb(16, 42, 22),   // success.muted tint
    },
    // ── daylight — GitHub Light High Contrast (Primer) ──────────────────────────
    Theme {
        name: "daylight",
        bg: Color::Rgb(255, 255, 255),          // canvas.default   #ffffff
        fg: Color::Rgb(14, 17, 22),             // fg.default       #0e1116
        dim: Color::Rgb(75, 83, 93),            // fg.muted         #4b535d
        accent: Color::Rgb(2, 76, 26),          // success.fg       #024c1a
        user: Color::Rgb(3, 73, 180),           // accent.fg        #0349b4
        assistant: Color::Rgb(2, 76, 26),       // success.fg       #024c1a
        thinking: Color::Rgb(116, 69, 0),       // attention.fg     #744500
        tool: Color::Rgb(116, 69, 0),           // attention.fg     #744500
        error: Color::Rgb(160, 17, 31),         // danger.fg        #a0111f
        spike: Color::Rgb(116, 69, 0),          // attention.fg     #744500
        border: Color::Rgb(110, 119, 129),      // border.default   #6e7781
        border_focus: Color::Rgb(2, 76, 26),    // success.fg       #024c1a
        selection_bg: Color::Rgb(218, 251, 225), // success.muted   #dafbe1
    },
];

/// Return the theme for `idx`, wrapping with modulo.
pub fn theme(idx: usize) -> &'static Theme {
    &THEMES[idx % THEME_COUNT]
}
