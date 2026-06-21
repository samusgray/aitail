pub type SessionId = String;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Source {
    Claude,
    Codex,
}

impl Source {
    pub fn label(self) -> &'static str {
        match self {
            Source::Claude => "claude",
            Source::Codex => "codex",
        }
    }
}

#[derive(Clone, Debug)]
pub enum Event {
    UserMessage { text: String },
    Assistant { text: String, model: String },
    Thinking { text: String },
    ToolCall { id: String, name: String, summary: String },
    ToolResult { id: String, ok: bool, summary: String, detail: String },
    Usage { input: u64, output: u64, cache_read: u64 },
    SessionMeta { cwd: String, model: String, source: Source },
    Unknown { raw_type: String },
}

#[derive(Clone, Debug, PartialEq)]
pub enum Annotation {
    Error,
    TokenSpike { tokens: u64 },
    FileTouched(String),
    CommandRun(String),
}

#[derive(Clone, Debug)]
pub struct Record {
    pub ts: Option<i64>,
    pub session_id: SessionId,
    pub kind: Event,
    pub annotations: Vec<Annotation>,
}

impl Record {
    pub fn new(session_id: SessionId, ts: Option<i64>, kind: Event) -> Self {
        Record { ts, session_id, kind, annotations: Vec::new() }
    }
}

/// Keep at most `max_lines` lines and `max_bytes` bytes of multi-line output,
/// appending an elision marker when truncated. Used for tool-result panels.
pub fn truncate_detail(s: &str, max_lines: usize, max_bytes: usize) -> String {
    let mut out = String::new();
    for (i, line) in s.lines().enumerate() {
        if i >= max_lines || out.len() + line.len() > max_bytes {
            out.push_str("…");
            break;
        }
        if i > 0 { out.push('\n'); }
        out.push_str(line);
    }
    out
}

/// Collapse internal whitespace to single spaces, trim, and ellipsize to `max` chars.
pub fn truncate_summary(s: &str, max: usize) -> String {
    let collapsed = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.chars().count() <= max {
        collapsed
    } else {
        let kept: String = collapsed.chars().take(max.saturating_sub(1)).collect();
        format!("{kept}…")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn collapses_whitespace_and_truncates() {
        assert_eq!(truncate_summary("hello   world\n  foo", 100), "hello world foo");
        assert_eq!(truncate_summary("abcdefghij", 5), "abcd…");
        assert_eq!(truncate_summary("  trimmed  ", 100), "trimmed");
    }

    #[test]
    fn truncate_detail_empty_stays_empty() {
        assert_eq!(truncate_detail("", 12, 2048), "");
    }

    #[test]
    fn truncate_detail_cuts_at_max_lines() {
        let input: String = (0..20).map(|i| format!("line{i}")).collect::<Vec<_>>().join("\n");
        let result = truncate_detail(&input, 5, 65536);
        // The result should end with … (elision marker)
        assert!(result.ends_with('…'), "expected elision marker, got: {result:?}");
        // The content before the … should have exactly 5 lines
        let before_ellipsis = result.trim_end_matches('…');
        assert_eq!(before_ellipsis.lines().count(), 5);
    }
}
