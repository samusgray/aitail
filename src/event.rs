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
    ToolResult { id: String, ok: bool, summary: String },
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
}
