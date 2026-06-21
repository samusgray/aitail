//! Fake but realistic data source for `--demo`. Mirrors the public shape of
//! `registry::spawn` and `tailer::spawn` so `main` can swap it in without any
//! other changes. Sessions stream scripted, looping activity in real time; some
//! are "live" (written now) and some idle, mixing Claude and Codex.

use crate::event::{Annotation, Event, Record, Source};
use crate::sources::SessionMeta;
use crate::tailer::{TailCmd, TailEvent};
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::{Duration, SystemTime};

/// One scripted session: identity for the sidebar plus its replay transcript.
struct Spec {
    id: &'static str,
    source: Source,
    model: &'static str,
    /// How long ago it was last written. `0` keeps it "live" (● dot).
    idle: Duration,
    tokens_in: u64,
    tokens_out: u64,
}

fn specs() -> Vec<Spec> {
    vec![
        Spec { id: "api-gateway",      source: Source::Claude, model: "claude-sonnet-4-5", idle: Duration::ZERO,             tokens_in: 48_200, tokens_out: 12_100 },
        Spec { id: "web-dashboard",    source: Source::Claude, model: "claude-sonnet-4-5", idle: Duration::ZERO,             tokens_in: 31_700, tokens_out: 7_400 },
        Spec { id: "auth-service",     source: Source::Codex,  model: "gpt-5-codex",       idle: Duration::from_secs(4 * 60), tokens_in: 92_100, tokens_out: 20_300 },
        Spec { id: "data-pipeline",    source: Source::Claude, model: "claude-haiku-4-5",  idle: Duration::from_secs(18 * 60), tokens_in: 12_400, tokens_out: 3_100 },
        Spec { id: "payments-api",     source: Source::Codex,  model: "gpt-5-codex",       idle: Duration::from_secs(60 * 60), tokens_in: 67_000, tokens_out: 9_800 },
        Spec { id: "migration-runner", source: Source::Claude, model: "claude-sonnet-4-5", idle: Duration::ZERO,             tokens_in: 200,    tokens_out: 40 },
    ]
}

fn meta_for(spec: &Spec, now: SystemTime, growth: u64) -> SessionMeta {
    // Live sessions accumulate tokens over time; idle ones stay put.
    let live = spec.idle.is_zero();
    let tokens_in = spec.tokens_in + if live { growth * 120 } else { 0 };
    let tokens_out = spec.tokens_out + if live { growth * 30 } else { 0 };
    let cost = crate::pricing::cost(tokens_in, tokens_out, spec.model);
    let ctx = crate::pricing::lookup(spec.model).context_window;
    let context_pct = Some(((tokens_in * 100 / ctx).min(100)) as u8);
    SessionMeta {
        id: spec.id.to_string(),
        source: spec.source,
        path: PathBuf::from(format!("/demo/{}", spec.id)),
        cwd: format!("/Users/dev/{}", spec.id),
        last_modified: now.checked_sub(spec.idle).unwrap_or(now),
        size: tokens_in,
        model: Some(spec.model.to_string()),
        tokens_in,
        tokens_out,
        cost,
        context_pct,
        project: Some(spec.id.to_string()),
        live, // the zero-idle specs are the "running" ones
        cwd_exists: true,
    }
}

/// Background "discovery": re-emits the session list every second, advancing
/// timestamps and token counts so the sidebar feels alive.
pub fn spawn_registry() -> Receiver<Vec<SessionMeta>> {
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        let specs = specs();
        let mut growth: u64 = 0;
        loop {
            let now = SystemTime::now();
            let sessions: Vec<SessionMeta> =
                specs.iter().map(|s| meta_for(s, now, growth)).collect();
            if tx.send(sessions).is_err() {
                break;
            }
            growth = growth.wrapping_add(1);
            std::thread::sleep(Duration::from_secs(1));
        }
    });
    rx
}

// ── transcript builders ─────────────────────────────────────────────────────

fn rec(id: &str, kind: Event) -> Record {
    Record::new(id.to_string(), None, kind)
}

fn user(id: &str, text: &str) -> Record {
    rec(id, Event::UserMessage { text: text.to_string() })
}
fn claude(id: &str, model: &str, text: &str) -> Record {
    rec(id, Event::Assistant { text: text.to_string(), model: model.to_string() })
}
fn thinking(id: &str, text: &str) -> Record {
    rec(id, Event::Thinking { text: text.to_string() })
}
fn tool(id: &str, name: &str, summary: &str) -> Record {
    rec(id, Event::ToolCall { id: "t".into(), name: name.to_string(), summary: summary.to_string() })
}
fn result(id: &str, ok: bool, detail: &str) -> Record {
    rec(id, Event::ToolResult { id: "t".into(), ok, summary: detail.lines().next().unwrap_or("").to_string(), detail: detail.to_string() })
}
fn usage(id: &str, input: u64, output: u64) -> Record {
    rec(id, Event::Usage { input, output, cache_read: 0 })
}

/// The scripted transcript for a demo session, in replay order.
fn script(id: &str) -> Vec<Record> {
    match id {
        "api-gateway" => vec![
            user(id, "The login endpoint returns 500 on expired tokens instead of 401. Fix it."),
            thinking(id, "Let me trace the token verification path before changing anything."),
            tool(id, "Grep", "\"verifyToken(\" · 3 matches"),
            result(id, true, "src/middleware/auth.ts:41\nsrc/routes/orders.ts:11\ntest/auth.spec.ts:27"),
            claude(id, "claude-sonnet-4-5", "Found it — line 41 calls verifyToken without await, so decoded is a pending Promise. decoded.sub is undefined and loadUser(undefined) throws, which surfaces as a 500 instead of a clean 401."),
            tool(id, "Edit", "src/middleware/auth.ts"),
            result(id, true, "Applied 1 edit · +6 -3"),
            tool(id, "Bash", "npm run test:auth"),
            result(id, true, "PASS  test/auth.spec.ts\n✓ 14 passed  (2.31s)"),
            claude(id, "claude-sonnet-4-5", "Fixed. verifyToken is now awaited and invalid tokens return 401 instead of crashing the request. All 14 auth tests pass."),
            usage(id, 48_200, 12_100),
        ],
        "web-dashboard" => {
            let mut spike = thinking(id, "I need to map every existing fetch call to a query key and a matching hook, preserve loading and error states, and make sure mutations still invalidate the right cache entries.");
            spike.annotations.push(Annotation::TokenSpike { tokens: 11_200 });
            vec![
                user(id, "Migrate the dashboard data layer from manual fetch() calls to the new useQuery hooks."),
                spike,
                tool(id, "Read", "src/hooks/useDashboard.ts"),
                result(id, true, "6  const [data,setData] = useState(null)\n7  useEffect(() => {\n8    fetch('/api/metrics').then(r => r.json()).then(setData)\n9  }, [])"),
                tool(id, "Edit", "src/hooks/useDashboard.ts"),
                result(id, true, "Applied 1 edit · +24 -31"),
                claude(id, "claude-sonnet-4-5", "Converted useDashboard to useQuery with key ['metrics']. Loading and error states are preserved, and mutations now invalidate ['metrics'] on success so the panel refetches automatically."),
                usage(id, 31_700, 7_400),
            ]
        }
        "auth-service" => {
            let mut err = result(id, false, "FAIL  test/session.spec.ts\nError: connect ECONNREFUSED 127.0.0.1:6379\n    at RedisClient.connect (src/store/redis.ts:88)");
            err.annotations.push(Annotation::Error);
            vec![
                user(id, "Run the integration suite and fix whatever is failing."),
                tool(id, "Bash", "npm run test:integration"),
                err,
                thinking(id, "ECONNREFUSED on 6379 means Redis is not running locally — the session store needs it. This is an environment problem, not a code bug. I'll start it and re-run."),
                tool(id, "Bash", "docker compose up -d redis"),
                result(id, true, "✓ Container auth-redis  Started  (0.9s)"),
                tool(id, "Bash", "npm run test:integration"),
                result(id, true, "PASS  test/session.spec.ts\n✓ 31 passed  (8.74s)"),
                claude(id, "gpt-5-codex", "The failure was a missing Redis instance, not a code defect. Started the redis container and re-ran — all 31 integration tests pass now."),
                usage(id, 92_100, 20_300),
            ]
        }
        "data-pipeline" => vec![
            user(id, "Add retry with exponential backoff to the S3 upload step."),
            tool(id, "Edit", "src/steps/upload.ts"),
            result(id, true, "Applied 1 edit · +12 -2"),
            claude(id, "claude-haiku-4-5", "Added exponential backoff (3 retries, 200ms → 800ms) around the upload call. Transient 5xx responses are now retried before the step fails."),
            usage(id, 12_400, 3_100),
        ],
        "payments-api" => vec![
            user(id, "Audit the refund flow for race conditions."),
            thinking(id, "Two concurrent refunds on the same charge could double-credit if the balance check and the ledger write aren't in one transaction."),
            tool(id, "Grep", "\"refund(\" · 2 matches"),
            result(id, true, "src/payments/refund.ts:34\ntest/refund.spec.ts:9"),
            claude(id, "gpt-5-codex", "Found a TOCTOU window in refund(): the balance check (line 34) and the ledger write (line 51) aren't in a single transaction, so two concurrent refunds can both pass the check. Recommend wrapping both in one SERIALIZABLE transaction or taking a row lock on the charge."),
            usage(id, 67_000, 9_800),
        ],
        "migration-runner" => vec![
            user(id, "Run the 0042 migration against staging."),
            thinking(id, "Checking the migration plan and current schema version before applying anything."),
            tool(id, "Bash", "migrate status --env staging"),
            result(id, true, "current: 0041_add_index\npending: 0042_backfill_user_region"),
        ],
        _ => vec![
            user(id, "Take a look at this project."),
            claude(id, "claude-sonnet-4-5", "On it."),
        ],
    }
}

/// Background tailer: on focus, replays the session's transcript with realistic
/// pacing, then pauses and loops. Switching focus is responsive (≤150 ms).
pub fn spawn_tailer() -> (Sender<TailCmd>, Receiver<TailEvent>) {
    let (cmd_tx, cmd_rx) = channel::<TailCmd>();
    let (ev_tx, ev_rx) = channel::<TailEvent>();
    let tick = Duration::from_millis(150);

    std::thread::spawn(move || {
        let mut script_lines: Vec<Record> = Vec::new();
        let mut idx = 0usize;
        let mut wait = Duration::ZERO;
        let mut active = false;

        loop {
            // Latest focus wins; reset the replay to its start.
            let mut latest = None;
            while let Ok(TailCmd::Focus(m)) = cmd_rx.try_recv() {
                latest = Some(m);
            }
            if let Some(m) = latest {
                if ev_tx.send(TailEvent::Cleared).is_err() {
                    return;
                }
                script_lines = script(&m.id);
                idx = 0;
                wait = Duration::ZERO;
                active = true;
            }

            if active {
                if wait > tick {
                    wait -= tick;
                } else if idx < script_lines.len() {
                    if ev_tx
                        .send(TailEvent::Record(Box::new(script_lines[idx].clone())))
                        .is_err()
                    {
                        return;
                    }
                    idx += 1;
                    // Vary the cadence a little so it feels organic.
                    wait = Duration::from_millis(700 + (idx as u64 % 4) * 180);
                } else {
                    // End of transcript: hold, then loop from the top.
                    if ev_tx.send(TailEvent::Cleared).is_err() {
                        return;
                    }
                    idx = 0;
                    wait = Duration::from_secs(3);
                }
            }

            std::thread::sleep(tick);
        }
    });

    (cmd_tx, ev_rx)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn demo_data_has_variety_and_names() {
        assert_eq!(specs().len(), 6);

        // auth-service shows a failed tool result (Error annotation).
        assert!(script("auth-service")
            .iter()
            .any(|r| r.annotations.iter().any(|a| matches!(a, Annotation::Error))));

        // web-dashboard shows a token-spike badge.
        assert!(script("web-dashboard")
            .iter()
            .any(|r| r.annotations.iter().any(|a| matches!(a, Annotation::TokenSpike { .. }))));

        // Every spec yields a meta whose cwd carries its project name + a model.
        let now = SystemTime::now();
        for s in specs() {
            let m = meta_for(&s, now, 3);
            assert!(m.cwd.ends_with(s.id), "cwd should embed the project name");
            assert!(m.model.is_some());
            assert!(!script(s.id).is_empty(), "every demo session has a transcript");
        }
    }
}
