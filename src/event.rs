pub type SessionId = String;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Source {
    Claude,
    Codex,
}

#[derive(Clone, Debug)]
pub enum Event {
    UserMessage { text: String },
    // `model` reserved: parsed per assistant turn, not yet surfaced in the feed.
    Assistant { text: String, #[allow(dead_code)] model: String },
    Thinking { text: String },
    // `id` reserved: for correlating a tool call with its result.
    ToolCall { #[allow(dead_code)] id: String, name: String, summary: String },
    ToolResult { #[allow(dead_code)] id: String, ok: bool, #[allow(dead_code)] summary: String, detail: String },
    Usage { input: u64, output: u64, cache_read: u64 },
    // reserved: internal session header; carried through but not rendered in the feed.
    #[allow(dead_code)]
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
    #[allow(dead_code)] // reserved: event timestamp, for future time-axis features
    pub ts: Option<i64>,
    #[allow(dead_code)] // reserved: owning session id, for cross-session features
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
            out.push('…');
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
