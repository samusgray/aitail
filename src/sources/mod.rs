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
    /// Working directory recorded in the session (may be stale/renamed).
    pub cwd: String,
    pub last_modified: SystemTime,
    #[allow(dead_code)] // reserved: file size, for future display
    pub size: u64,
    pub model: Option<String>,
    pub tokens_in: u64,
    pub tokens_out: u64,
    pub cost: f64,
    pub context_pct: Option<u8>,
    /// Resolved project/repo name (git root preferred), set during enrichment.
    pub project: Option<String>,
    /// True when an agent is genuinely running for this session right now
    /// (Claude status=busy + live pid, or a live Codex pid).
    pub live: bool,
    /// False when `cwd` no longer exists on disk (dead/renamed history).
    pub cwd_exists: bool,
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

/// True when `cwd` still exists on disk. A renamed/deleted project (e.g. an old
/// pre-rename path) is dead history and shouldn't clutter the default view.
pub fn cwd_exists(cwd: &str) -> bool {
    !cwd.is_empty() && std::path::Path::new(cwd).exists()
}

/// Resolve a friendly project name for a working directory: the basename of its
/// git repo root, walking up to the nearest `.git`. Worktrees (whose `.git` is a
/// file pointing into `<main>/.git/worktrees/<name>`) resolve to the MAIN repo's
/// name, so `…/stream/.worktrees/x/src-tauri` becomes `stream` rather than
/// `src-tauri`. Falls back to the cwd basename when no repo is found.
pub fn project_name(cwd: &str) -> Option<String> {
    if cwd.is_empty() {
        return None;
    }
    let basename = |p: &std::path::Path| p.file_name().and_then(|n| n.to_str()).map(String::from);

    let mut dir: &std::path::Path = std::path::Path::new(cwd);
    loop {
        let git = dir.join(".git");
        if git.is_dir() {
            return basename(dir);
        }
        if git.is_file() {
            if let Ok(txt) = std::fs::read_to_string(&git) {
                if let Some(p) = txt.lines().next().and_then(|l| l.strip_prefix("gitdir:")) {
                    if let Some(idx) = p.find("/.git/worktrees/") {
                        return basename(std::path::Path::new(p[..idx].trim()));
                    }
                }
            }
            return basename(dir);
        }
        match dir.parent() {
            Some(p) => dir = p,
            None => break,
        }
    }
    basename(std::path::Path::new(cwd))
}

/// Read up to the first `max` bytes of a file and return the complete lines
/// found (dropping a possibly-partial last line). Codex records the cwd/model
/// in `session_meta` at the head, which a tail-only scan misses on big files.
pub fn head_lines(path: &std::path::Path, max: usize) -> Vec<String> {
    use std::io::Read;
    let Ok(mut f) = std::fs::File::open(path) else { return vec![] };
    let mut buf = vec![0u8; max];
    let Ok(n) = f.read(&mut buf) else { return vec![] };
    buf.truncate(n);
    let full = n < max; // read the whole (small) file → last line is complete
    let text = String::from_utf8_lossy(&buf);
    let mut lines: Vec<String> = text.lines().map(|l| l.to_string()).collect();
    if !full && !lines.is_empty() {
        lines.pop(); // last line may be partial
    }
    lines
}
