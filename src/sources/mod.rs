pub mod claude;
pub mod codex;
pub mod common_jsonl;

pub(crate) use claude::iso_to_millis as claude_ts;

use crate::event::{Record, SessionId, Source};
use std::path::PathBuf;
use std::time::SystemTime;

#[derive(Clone, Debug)]
pub struct SessionMeta {
    pub id: SessionId,
    pub source: Source,
    pub path: PathBuf,
    #[allow(dead_code)] // reserved: working directory, for future grouping/display
    pub cwd: String,
    pub last_modified: SystemTime,
    #[allow(dead_code)] // reserved: file size, for future display
    pub size: u64,
    pub model: Option<String>,
    pub tokens_in: u64,
    pub tokens_out: u64,
    pub cost: f64,
    pub context_pct: Option<u8>,
}

#[derive(Clone, Debug, Default)]
pub struct SessionStats {
    pub model: Option<String>,
    pub tokens_in: u64,
    pub tokens_out: u64,
    pub context_window: Option<u64>,
    /// Working directory of the session, used to derive a project/repo name.
    pub cwd: Option<String>,
}

pub trait Adapter: Send + Sync {
    fn source(&self) -> Source;
    fn discover(&self) -> Vec<SessionMeta>;
    fn parse(&self, line: &str, session_id: &SessionId) -> Vec<Record>;
    fn session_stats(&self, path: &std::path::Path) -> SessionStats;
}

/// Read up to the last `max` bytes of a file and return the complete lines
/// found (dropping a possibly-partial first line). Best-effort; empty on error.
pub fn tail_lines(path: &std::path::Path, max: u64) -> Vec<String> {
    use std::io::{Read, Seek, SeekFrom};
    let Ok(mut f) = std::fs::File::open(path) else { return vec![] };
    let Ok(len) = f.metadata().map(|m| m.len()) else { return vec![] };
    let start = len.saturating_sub(max);
    if f.seek(SeekFrom::Start(start)).is_err() {
        return vec![];
    }
    let mut buf = Vec::new();
    if f.read_to_end(&mut buf).is_err() {
        return vec![];
    }
    let text = String::from_utf8_lossy(&buf);
    let mut lines: Vec<String> = text.lines().map(|l| l.to_string()).collect();
    if start > 0 && !lines.is_empty() {
        lines.remove(0); // first line may be partial
    }
    lines
}
