use crate::event::{Event, Record, Source};
use crate::registry::is_active;
use crate::sources::SessionMeta;
use crate::tailer::TailEvent;
use crossterm::event::KeyCode;
use std::time::{Duration, SystemTime};

/// Maximum number of feed records retained in memory; older records are dropped
/// from the front so tailing a huge log never grows unbounded.
const FEED_CAP: usize = 2000;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Filter { Live, Active, All }

impl Filter {
    /// Short label for the sidebar footer.
    pub fn label(self) -> &'static str {
        match self {
            Filter::Live => "live",
            Filter::Active => "active",
            Filter::All => "all",
        }
    }
    /// Cycle order on the `a` key, narrowing first so the first press never
    /// dumps the full firehose: active (default) → live → all → active.
    fn next(self) -> Filter {
        match self {
            Filter::Active => Filter::Live,
            Filter::Live => Filter::All,
            Filter::All => Filter::Active,
        }
    }
}

pub enum Action { None, Quit, Focus(SessionMeta) }

pub struct AppState {
    pub sessions: Vec<SessionMeta>,
    pub selected: usize,
    pub focused: Option<String>,
    pub feed: Vec<Record>,
    pub scroll: usize,
    pub follow: bool,
    pub filter: Filter,
    pub tokens_in: u64,
    pub tokens_out: u64,
    pub cache_read: u64,
    pub show_digest: bool,
    pub theme_idx: usize,
    pub context_pct: Option<u8>,
    pub focused_model: Option<String>,
    pub focused_source: Option<Source>,
    pub active_window: Duration,
    /// Max scroll offset (in lines) from the last feed render; lets key handling
    /// clamp scrolling without knowing the viewport height itself.
    pub max_scroll: std::cell::Cell<usize>,
}

impl AppState {
    pub fn new() -> Self {
        AppState {
            sessions: Vec::new(),
            selected: 0,
            focused: None,
            feed: Vec::new(),
            scroll: 0,
            follow: true,
            filter: Filter::Active,
            tokens_in: 0,
            tokens_out: 0,
            cache_read: 0,
            show_digest: false,
            theme_idx: 0,
            context_pct: None,
            focused_model: None,
            focused_source: None,
            active_window: Duration::from_secs(4 * 3600),
            max_scroll: std::cell::Cell::new(0),
        }
    }

    /// Sessions to show given the current filter, most-recent first (the
    /// incoming list is already sorted by the registry).
    pub fn visible(&self, now: SystemTime) -> Vec<&SessionMeta> {
        // `sessions` is sorted most-recent first.
        let pass = |s: &SessionMeta| match self.filter {
            Filter::All => true,
            // Active: anything genuinely live (always — even if its recorded cwd is
            // stale), plus idle sessions that are recent AND still on disk.
            Filter::Active => s.live || (s.cwd_exists && is_active(s, now, self.active_window)),
            Filter::Live => s.live,
        };

        // `all` shows everything verbatim; live/active dedupe by project so the
        // same repo doesn't appear many times. Genuinely-live sessions are always
        // shown (distinct running work); only idle duplicates collapse.
        if self.filter == Filter::All {
            return self.sessions.iter().filter(|s| pass(s)).collect();
        }

        // Dedupe by project (one row per repo), regardless of which agent —
        // sessions with no resolved project fall back to their id so distinct
        // unknowns never collapse together.
        fn key(s: &SessionMeta) -> String {
            s.project.clone().unwrap_or_else(|| s.id.clone())
        }
        let live_keys: std::collections::HashSet<_> = self
            .sessions
            .iter()
            .filter(|s| pass(s) && s.live)
            .map(key)
            .collect();

        let mut seen = std::collections::HashSet::new();
        let mut out = Vec::new();
        for s in self.sessions.iter().filter(|s| pass(s)) {
            if s.live {
                out.push(s);
            } else {
                let k = key(s);
                if !live_keys.contains(&k) && seen.insert(k) {
                    out.push(s);
                }
            }
        }
        out
    }

    pub fn update_sessions(&mut self, sessions: Vec<SessionMeta>, now: SystemTime) {
        self.sessions = sessions;
        let visible_count = self.visible(now).len();
        if visible_count > 0 && self.selected >= visible_count {
            self.selected = visible_count - 1;
        }
    }

    pub fn on_key(&mut self, key: KeyCode, now: SystemTime) -> Action {
        let count = self.visible(now).len();
        match key {
            KeyCode::Char('q') | KeyCode::Esc => return Action::Quit,
            KeyCode::Char('a') => self.filter = self.filter.next(),
            KeyCode::Char('h') => self.filter = Filter::All,
            KeyCode::Char('d') => self.show_digest = !self.show_digest,
            KeyCode::Char('t') => {
                self.theme_idx = (self.theme_idx + 1) % crate::ui::theme::THEME_COUNT;
            }
            KeyCode::Up => self.selected = self.selected.saturating_sub(1),
            KeyCode::Down => {
                if count > 0 && self.selected + 1 < count {
                    self.selected += 1;
                }
            }
            // ── feed scrolling (the focused-session log) ──────────────────────
            // Arrows select sessions; j/k + PageUp/Down + g/G scroll the feed.
            KeyCode::Char('k') => self.scroll_feed(-1),
            KeyCode::Char('j') => self.scroll_feed(1),
            KeyCode::PageUp => self.scroll_feed(-10),
            KeyCode::PageDown | KeyCode::Char(' ') => self.scroll_feed(10),
            KeyCode::Home | KeyCode::Char('g') => {
                self.follow = false;
                self.scroll = 0;
            }
            KeyCode::End | KeyCode::Char('G') => {
                self.follow = true;
                self.scroll = self.max_scroll.get();
            }
            KeyCode::Char('n') => self.jump_flagged(now, true),
            KeyCode::Char('N') => self.jump_flagged(now, false),
            KeyCode::Enter => {
                let visible = self.visible(now);
                if let Some(meta) = visible.get(self.selected).copied().cloned() {
                    self.focused = Some(meta.id.clone());
                    self.follow = true;
                    self.scroll = 0;
                    return Action::Focus(meta);
                }
            }
            _ => {}
        }
        Action::None
    }

    /// Scroll the focused feed by `delta` lines (negative = up). Scrolling up
    /// detaches follow mode; reaching the last line re-enables it so new records
    /// keep streaming into view. Clamped to the max offset reported by the last
    /// render.
    fn scroll_feed(&mut self, delta: i64) {
        let max = self.max_scroll.get();
        let base = if self.follow { max } else { self.scroll.min(max) };
        let next = (base as i64 + delta).clamp(0, max as i64) as usize;
        self.scroll = next;
        self.follow = next >= max;
    }

    fn jump_flagged(&mut self, _now: SystemTime, forward: bool) {
        self.follow = false;
        // Line offset of each record, paired with whether it carries an annotation.
        let mut acc = 0usize;
        let flagged: Vec<usize> = self
            .feed
            .iter()
            .filter_map(|r| {
                let off = acc;
                acc += crate::ui::feed::record_line_count(r);
                (!r.annotations.is_empty()).then_some(off)
            })
            .collect();
        let cur = self.scroll;
        let target = if forward {
            flagged.iter().find(|&&off| off > cur).copied()
        } else {
            flagged.iter().rev().find(|&&off| off < cur).copied()
        };
        if let Some(off) = target {
            self.scroll = off.min(self.max_scroll.get());
        }
    }

    pub fn ingest(&mut self, ev: TailEvent) {
        match ev {
            TailEvent::Cleared => {
                self.feed.clear();
                self.scroll = 0;
                self.follow = true;
                self.max_scroll.set(0);
                self.tokens_in = 0;
                self.tokens_out = 0;
                self.cache_read = 0;
            }
            TailEvent::Record(rec) => {
                if let Event::Usage { input, output, cache_read } = &rec.kind {
                    self.tokens_in += input;
                    self.tokens_out += output;
                    self.cache_read += cache_read;
                    let input_val = *input;
                    let focused_model = self.focused_model.clone();
                    if let Some(model) = focused_model {
                        let ctx_window = crate::pricing::lookup(&model).context_window;
                        let pct = (input_val * 100 / ctx_window).min(100) as u8;
                        self.context_pct = Some(pct);
                    }
                }
                self.feed.push(*rec);
                if self.feed.len() > FEED_CAP {
                    let dropped = self.feed.len() - FEED_CAP;
                    // Lines removed from the top, so the viewport offset shifts up.
                    let lines_dropped: usize = self.feed[..dropped]
                        .iter()
                        .map(crate::ui::feed::record_line_count)
                        .sum();
                    self.feed.drain(..dropped);
                    if !self.follow {
                        self.scroll = self.scroll.saturating_sub(lines_dropped);
                    }
                }
                // In follow mode the renderer pins to the bottom; `scroll` is only
                // consulted when the user has scrolled up (follow == false).
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::time::Duration;

    fn meta(id: &str, secs_ago: u64) -> SessionMeta {
        SessionMeta {
            id: id.to_string(), source: Source::Claude, path: PathBuf::from("/tmp/x"),
            cwd: "/tmp".into(), last_modified: SystemTime::now() - Duration::from_secs(secs_ago),
            size: 1,
            model: None,
            tokens_in: 0,
            tokens_out: 0,
            cost: 0.0,
            context_pct: None,
            project: Some(id.to_string()),
            live: false,
            cwd_exists: true,
        }
    }

    #[test]
    fn filter_a_cycles_live_active_all() {
        let mut app = AppState::new();
        let now = SystemTime::now();
        // running = genuinely live; recent = active but idle; stale = neither.
        let mut running = meta("running", 5);
        running.live = true;
        app.update_sessions(
            vec![running, meta("recent", 600), meta("stale", 100_000)],
            now,
        );

        // Default Active: live + recent (stale hidden).
        assert_eq!(app.filter, Filter::Active);
        assert_eq!(app.visible(now).len(), 2);

        // a → Live: only the genuinely-running session (narrows first).
        app.on_key(KeyCode::Char('a'), now);
        assert_eq!(app.filter, Filter::Live);
        assert_eq!(app.visible(now).len(), 1);
        assert_eq!(app.visible(now)[0].id, "running");

        // a → All (everything, no dedup).
        app.on_key(KeyCode::Char('a'), now);
        assert_eq!(app.filter, Filter::All);
        assert_eq!(app.visible(now).len(), 3);

        // a → back to Active.
        app.on_key(KeyCode::Char('a'), now);
        assert_eq!(app.filter, Filter::Active);
    }

    #[test]
    fn dedup_collapses_same_project_across_agents() {
        let mut app = AppState::new();
        let now = SystemTime::now();
        // Same repo "stream" via two different agents, both idle and recent.
        let mut claude = meta("c", 10);
        claude.source = Source::Claude;
        claude.project = Some("stream".into());
        let mut codex = meta("x", 20);
        codex.source = Source::Codex;
        codex.project = Some("stream".into());
        app.update_sessions(vec![claude, codex], now);

        // Active dedupes by project across agents → a single "stream" row.
        assert_eq!(app.visible(now).len(), 1);
        assert_eq!(app.visible(now)[0].id, "c"); // most recent kept
    }

    #[test]
    fn active_dedupes_by_project_and_hides_dead() {
        let mut app = AppState::new();
        let now = SystemTime::now();
        // Two idle sessions in the same project, one dead-path session.
        let mut a = meta("a", 10);
        a.project = Some("stream".into());
        let mut b = meta("b", 20);
        b.project = Some("stream".into());
        let mut dead = meta("dead", 30);
        dead.project = Some("oldname".into());
        dead.cwd_exists = false;
        app.update_sessions(vec![a, b, dead], now);

        // Active: the two "stream" sessions collapse to one; the dead path is hidden.
        let vis = app.visible(now);
        assert_eq!(vis.len(), 1);
        assert_eq!(vis[0].id, "a"); // most recent of the project kept

        // All: nothing hidden, no dedup.
        app.filter = Filter::All;
        assert_eq!(app.visible(now).len(), 3);
    }

    #[test]
    fn quit_key_returns_quit() {
        let mut app = AppState::new();
        assert!(matches!(app.on_key(KeyCode::Char('q'), SystemTime::now()), Action::Quit));
    }

    #[test]
    fn enter_focuses_selected_session() {
        let mut app = AppState::new();
        let now = SystemTime::now();
        app.update_sessions(vec![meta("a", 5), meta("b", 6)], now);
        app.selected = 1;
        match app.on_key(KeyCode::Enter, now) {
            Action::Focus(m) => assert_eq!(m.id, "b"),
            _ => panic!("expected Focus"),
        }
        assert_eq!(app.focused.as_deref(), Some("b"));
    }

    #[test]
    fn cleared_event_resets_feed_and_tokens() {
        let mut app = AppState::new();
        app.tokens_in = 99;
        app.feed.push(Record::new("s".into(), None, Event::Unknown { raw_type: "x".into() }));
        app.ingest(TailEvent::Cleared);
        assert!(app.feed.is_empty());
        assert_eq!(app.tokens_in, 0);
    }

    #[test]
    fn usage_records_accumulate_token_totals() {
        let mut app = AppState::new();
        let rec = Record::new("s".into(), None, Event::Usage { input: 100, output: 20, cache_read: 5 });
        app.ingest(TailEvent::Record(Box::new(rec)));
        assert_eq!((app.tokens_in, app.tokens_out, app.cache_read), (100, 20, 5));
        assert_eq!(app.feed.len(), 1);
    }

    #[test]
    fn active_window_field_controls_visibility() {
        let mut app = AppState::new();
        let now = SystemTime::now();
        app.update_sessions(vec![meta("s", 100)], now);

        app.active_window = Duration::from_secs(60);
        assert_eq!(app.visible(now).len(), 0, "100s-old session hidden by 60s window");

        app.active_window = Duration::from_secs(3600);
        assert_eq!(app.visible(now).len(), 1, "widened window makes it visible");
    }

    #[test]
    fn feed_is_bounded() {
        let mut app = AppState::new();
        for i in 0..(FEED_CAP + 50) {
            let rec = Record::new(
                "s".into(),
                None,
                Event::Unknown { raw_type: format!("t{i}") },
            );
            app.ingest(TailEvent::Record(Box::new(rec)));
        }
        assert_eq!(app.feed.len(), FEED_CAP);
    }

    #[test]
    fn t_key_cycles_theme() {
        let mut app = AppState::new();
        assert_eq!(app.theme_idx, 0);
        app.on_key(KeyCode::Char('t'), SystemTime::now());
        assert_eq!(app.theme_idx, 1 % crate::ui::theme::THEME_COUNT);
    }

    #[test]
    fn usage_updates_context_pct_from_focused_model() {
        let mut app = AppState::new();
        app.focused_model = Some("claude-sonnet-4-5".to_string()); // 200k window
        let rec = Record::new("s".into(), None, Event::Usage { input: 100_000, output: 0, cache_read: 0 });
        app.ingest(TailEvent::Record(Box::new(rec)));
        assert_eq!(app.context_pct, Some(50)); // 100k / 200k
    }

    #[test]
    fn update_sessions_clamps_selected_to_visible_count() {
        let mut app = AppState::new();
        let now = SystemTime::now();

        // Create sessions: 2 fresh (visible under Active filter), 1 stale (hidden)
        let sessions = vec![
            meta("fresh1", 5),
            meta("fresh2", 10),
            meta("stale", 100_000),  // stale, hidden by Active filter
        ];

        app.filter = Filter::Active;
        // Set selected to 2, which is valid for total sessions (3) but beyond visible (2)
        app.selected = 2;

        // After update_sessions with Active filter, visible count is 2
        // so selected should be clamped to 1
        app.update_sessions(sessions, now);

        let visible_count = app.visible(now).len();
        assert_eq!(visible_count, 2, "Active filter should hide the stale session");
        assert_eq!(app.selected, 1, "selected should be clamped to visible_count - 1");
    }

    #[test]
    fn feed_scroll_keys_move_and_toggle_follow() {
        let mut app = AppState::new();
        let now = SystemTime::now();
        // Simulate a feed taller than the viewport: the last render reported a
        // maximum scroll offset of 50 lines, and we start following the bottom.
        app.max_scroll.set(50);
        app.follow = true;

        // 'k' scrolls up one line from the bottom and detaches follow.
        app.on_key(KeyCode::Char('k'), now);
        assert!(!app.follow);
        assert_eq!(app.scroll, 49);

        // PageUp moves up 10 lines.
        app.on_key(KeyCode::PageUp, now);
        assert_eq!(app.scroll, 39);

        // 'g'/Home jumps to the top.
        app.on_key(KeyCode::Char('g'), now);
        assert_eq!(app.scroll, 0);
        assert!(!app.follow);

        // 'G' jumps to the bottom and re-enables follow.
        app.on_key(KeyCode::Char('G'), now);
        assert!(app.follow);
        assert_eq!(app.scroll, 50);
    }
}
