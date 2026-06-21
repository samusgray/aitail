use crate::sources::{Adapter, SessionMeta, SessionStats};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

/// Discover every session across all adapters, most-recently-modified first.
/// Discovery only (stat-based): per-session stats are populated separately by
/// `enrich_stats` so we don't re-read every file on every poll.
pub fn discover_all(adapters: &[Box<dyn Adapter>]) -> Vec<SessionMeta> {
    let mut all: Vec<SessionMeta> =
        adapters.iter().flat_map(|a| a.discover()).collect();
    all.sort_by_key(|m| std::cmp::Reverse(m.last_modified));
    all
}

/// Caches expensive per-session stats keyed by path, invalidated by mtime so a
/// session's file is only re-read when it actually changes.
pub struct StatsCache(HashMap<PathBuf, (SystemTime, SessionStats)>);

impl StatsCache {
    pub fn new() -> Self {
        StatsCache(HashMap::new())
    }
}

/// Fill in per-session stats (model, tokens, cost, context_pct), reusing cached
/// `SessionStats` when the file's mtime is unchanged. Each session is mapped to
/// its owning adapter by `source`.
pub fn enrich_stats(
    sessions: &mut [SessionMeta],
    adapters: &[Box<dyn Adapter>],
    cache: &mut StatsCache,
    liveness: &crate::liveness::Liveness,
) {
    for meta in sessions.iter_mut() {
        let Some(adapter) = adapters.iter().find(|a| a.source() == meta.source) else {
            continue;
        };

        let stats = match cache.0.get(&meta.path) {
            Some((mtime, stats)) if *mtime == meta.last_modified => stats.clone(),
            _ => {
                let stats = adapter.session_stats(&meta.path);
                cache.0.insert(meta.path.clone(), (meta.last_modified, stats.clone()));
                stats
            }
        };

        meta.tokens_in = stats.tokens_in;
        meta.tokens_out = stats.tokens_out;
        // Fill the cwd from the session file when discovery left it blank
        // (Codex sessions carry no cwd in their filename).
        if meta.cwd.is_empty() {
            if let Some(cwd) = stats.cwd {
                meta.cwd = cwd;
            }
        }
        if let Some(model) = stats.model {
            let ctx = stats
                .context_window
                .unwrap_or_else(|| crate::pricing::lookup(&model).context_window);
            if let Some(pct) = (stats.tokens_in * 100).checked_div(ctx) {
                meta.context_pct = Some(pct.min(100) as u8);
            }
            meta.cost = crate::pricing::cost(stats.tokens_in, stats.tokens_out, &model);
            meta.model = Some(model);
        }

        // Truthful liveness, then identity. For a live session prefer the
        // process's REAL cwd (handles a repo renamed/moved mid-session — the
        // recorded cwd is frozen at session start).
        meta.live = liveness.is_live(meta.source, &meta.id);
        if meta.live {
            if let Some(real) = liveness.live_cwd(meta.source, &meta.id) {
                meta.cwd = real.to_string();
            }
        }
        meta.project = crate::sources::project_name(&meta.cwd);
        meta.cwd_exists = crate::sources::cwd_exists(&meta.cwd);
    }
}

/// A session is "active" if it was modified within `window` of `now`.
pub fn is_active(meta: &SessionMeta, now: SystemTime, window: Duration) -> bool {
    now.duration_since(meta.last_modified).map(|d| d <= window).unwrap_or(true)
}

/// Spawn a background thread that re-discovers sessions every second and pushes
/// the merged list to the returned receiver.
pub fn spawn(adapters: Arc<Vec<Box<dyn Adapter>>>) -> Receiver<Vec<SessionMeta>> {
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        let mut cache = StatsCache::new();
        loop {
            let liveness = crate::liveness::Liveness::sample();
            let mut merged = discover_all(&adapters);
            enrich_stats(&mut merged, &adapters, &mut cache, &liveness);
            if tx.send(merged).is_err() {
                break; // UI dropped the receiver; exit thread.
            }
            std::thread::sleep(Duration::from_secs(1));
        }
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
            project: None,
            live: false,
            cwd_exists: true,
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
    fn enrich_stats_populates_and_caches_by_mtime() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::sync::Arc;

        struct StatsAdapter {
            meta: SessionMeta,
            calls: Arc<AtomicUsize>,
        }
        impl Adapter for StatsAdapter {
            fn source(&self) -> Source { self.meta.source }
            fn discover(&self) -> Vec<SessionMeta> { vec![self.meta.clone()] }
            fn parse(&self, _l: &str, _s: &SessionId) -> Vec<Record> { vec![] }
            fn session_stats(&self, _path: &std::path::Path) -> crate::sources::SessionStats {
                self.calls.fetch_add(1, Ordering::SeqCst);
                crate::sources::SessionStats {
                    model: Some("claude-sonnet-4-5".to_string()),
                    tokens_in: 50_000,
                    tokens_out: 5_000,
                    context_window: Some(200_000),
                    cwd: Some("/Users/dev/myproject".to_string()),
                }
            }
        }

        let calls = Arc::new(AtomicUsize::new(0));
        let mut base = meta("sess", Source::Claude, 0);
        base.cwd = String::new(); // force enrich to fill cwd from session_stats
        let adapters: Vec<Box<dyn Adapter>> =
            vec![Box::new(StatsAdapter { meta: base, calls: calls.clone() })];

        let mut cache = StatsCache::new();
        let mut merged = discover_all(&adapters);
        // discover_all alone does not populate stats.
        assert_eq!(merged[0].model, None);

        let live = crate::liveness::Liveness::default();
        enrich_stats(&mut merged, &adapters, &mut cache, &live);
        assert_eq!(merged.len(), 1);
        assert_eq!(merged[0].model.as_deref(), Some("claude-sonnet-4-5"));
        assert_eq!(merged[0].tokens_in, 50_000);
        assert_eq!(merged[0].tokens_out, 5_000);
        assert!(merged[0].cost > 0.0);
        assert_eq!(merged[0].context_pct, Some(25)); // 50k / 200k = 25%
        assert_eq!(merged[0].project.as_deref(), Some("myproject")); // cwd basename
        assert!(!merged[0].cwd_exists, "/Users/dev/myproject does not exist");
        assert!(!merged[0].live, "no liveness configured");
        assert_eq!(calls.load(Ordering::SeqCst), 1);

        // Same mtime → cached, no second session_stats call.
        let mut again = discover_all(&adapters);
        enrich_stats(&mut again, &adapters, &mut cache, &live);
        assert_eq!(again[0].tokens_in, 50_000);
        assert_eq!(calls.load(Ordering::SeqCst), 1, "stats should be served from cache");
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
