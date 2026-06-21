use crate::sources::{Adapter, SessionMeta};
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

/// Discover every session across all adapters, most-recently-modified first.
pub fn discover_all(adapters: &[Box<dyn Adapter>]) -> Vec<SessionMeta> {
    let mut all: Vec<SessionMeta> = adapters.iter().flat_map(|a| a.discover()).collect();
    all.sort_by(|a, b| b.last_modified.cmp(&a.last_modified));
    all
}

/// A session is "active" if it was modified within `window` of `now`.
pub fn is_active(meta: &SessionMeta, now: SystemTime, window: Duration) -> bool {
    now.duration_since(meta.last_modified).map(|d| d <= window).unwrap_or(true)
}

/// Spawn a background thread that re-discovers sessions every second and pushes
/// the merged list to the returned receiver.
pub fn spawn(adapters: Arc<Vec<Box<dyn Adapter>>>) -> Receiver<Vec<SessionMeta>> {
    let (tx, rx) = channel();
    std::thread::spawn(move || loop {
        let merged = discover_all(&adapters);
        if tx.send(merged).is_err() {
            break; // UI dropped the receiver; exit thread.
        }
        std::thread::sleep(Duration::from_secs(1));
    });
    rx
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::event::{Record, SessionId, Source};
    use std::path::PathBuf;

    struct FakeAdapter {
        source: Source,
        sessions: Vec<SessionMeta>,
    }
    impl Adapter for FakeAdapter {
        fn source(&self) -> Source { self.source }
        fn discover(&self) -> Vec<SessionMeta> { self.sessions.clone() }
        fn parse(&self, _l: &str, _s: &SessionId) -> Vec<Record> { vec![] }
        fn session_stats(&self, _path: &std::path::Path) -> crate::sources::SessionStats { Default::default() }
    }

    fn meta(id: &str, source: Source, secs_ago: u64) -> SessionMeta {
        SessionMeta {
            id: id.to_string(),
            source,
            path: PathBuf::from(format!("/tmp/{id}.jsonl")),
            cwd: "/tmp".to_string(),
            last_modified: SystemTime::now() - Duration::from_secs(secs_ago),
            size: 10,
            model: None,
            tokens_in: 0,
            tokens_out: 0,
            cost: 0.0,
            context_pct: None,
        }
    }

    #[test]
    fn merges_and_sorts_by_recency() {
        let a = FakeAdapter { source: Source::Claude, sessions: vec![meta("old", Source::Claude, 300)] };
        let b = FakeAdapter { source: Source::Codex, sessions: vec![meta("new", Source::Codex, 5)] };
        let adapters: Vec<Box<dyn Adapter>> = vec![Box::new(a), Box::new(b)];
        let merged = discover_all(&adapters);
        assert_eq!(merged.len(), 2);
        assert_eq!(merged[0].id, "new"); // most recent first
    }

    #[test]
    fn active_window_filters_old_sessions() {
        let now = SystemTime::now();
        let fresh = meta("f", Source::Claude, 10);
        let stale = meta("s", Source::Claude, 10_000);
        let window = Duration::from_secs(3600);
        assert!(is_active(&fresh, now, window));
        assert!(!is_active(&stale, now, window));
    }
}
