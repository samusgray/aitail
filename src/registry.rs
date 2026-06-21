use crate::sources::{Adapter, SessionMeta};
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

/// Discover every session across all adapters, most-recently-modified first.
/// Also populates per-session stats (model, tokens, cost, context_pct) by calling
/// `adapter.session_stats(&meta.path)` for each discovered session.
pub fn discover_all(adapters: &[Box<dyn Adapter>]) -> Vec<SessionMeta> {
    let mut all: Vec<SessionMeta> = adapters.iter().flat_map(|a| {
        let mut sessions = a.discover();
        for meta in &mut sessions {
            let stats = a.session_stats(&meta.path);
            meta.tokens_in = stats.tokens_in;
            meta.tokens_out = stats.tokens_out;
            if let Some(model) = stats.model {
                let ctx = stats.context_window
                    .unwrap_or_else(|| crate::pricing::lookup(&model).context_window);
                if ctx > 0 {
                    meta.context_pct =
                        Some((stats.tokens_in * 100 / ctx).min(100) as u8);
                }
                meta.cost = crate::pricing::cost(stats.tokens_in, stats.tokens_out, &model);
                meta.model = Some(model);
            }
        }
        sessions
    }).collect();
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
    fn discover_all_populates_session_stats() {
        struct StatsAdapter {
            meta: SessionMeta,
        }
        impl Adapter for StatsAdapter {
            fn source(&self) -> Source { self.meta.source }
            fn discover(&self) -> Vec<SessionMeta> { vec![self.meta.clone()] }
            fn parse(&self, _l: &str, _s: &SessionId) -> Vec<Record> { vec![] }
            fn session_stats(&self, _path: &std::path::Path) -> crate::sources::SessionStats {
                crate::sources::SessionStats {
                    model: Some("claude-sonnet-4-5".to_string()),
                    tokens_in: 50_000,
                    tokens_out: 5_000,
                    context_window: Some(200_000),
                }
            }
        }

        let base = meta("sess", Source::Claude, 0);
        let adapters: Vec<Box<dyn Adapter>> = vec![Box::new(StatsAdapter { meta: base })];
        let merged = discover_all(&adapters);
        assert_eq!(merged.len(), 1);
        assert_eq!(merged[0].model.as_deref(), Some("claude-sonnet-4-5"));
        assert_eq!(merged[0].tokens_in, 50_000);
        assert_eq!(merged[0].tokens_out, 5_000);
        assert!(merged[0].cost > 0.0);
        assert_eq!(merged[0].context_pct, Some(25)); // 50k / 200k = 25%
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
