# atail — Design Spec

**Date:** 2026-06-21
**Status:** Approved for planning

## Summary

`atail` is a Rust + [ratatui](https://ratatui.rs) terminal UI that tails the logs
produced by coding-agent harnesses (Claude Code, Codex, later OpenCode) and renders
them in real time as a clean, readable feed. Its primary job is **live reading /
observability**: following what an agent is doing right now without squinting at raw
JSONL. A master-detail layout lists active sessions in a sidebar and shows the focused
session's normalized event feed in the main pane, with rule-based callouts for errors,
token/cost spikes, and file/command activity.

## Goals (v1)

- Live, readable feed of a focused agent session, updating in real time.
- Master-detail UI: sidebar of sessions + main feed pane + status bar.
- Two log sources behind a shared adapter trait: **Claude Code** and **Codex**.
- Sidebar defaults to **active/recent** sessions, with a toggle to browse **all history**.
- Clean rendering as the baseline, plus heuristic callouts:
  - errors & failures
  - token/cost spikes (+ running token/cost readout for the focused session)
  - file & command activity (+ optional digest)
- Resilient to malformed/unknown records and huge files (Codex rollouts can reach GBs).

## Non-goals (v1)

- OpenCode support (its fragmented storage / SSE API is a later adapter; the design
  reserves room for it but does not implement it).
- Split-pane / tiled multi-session viewing (single focused feed only).
- Persistence, indexing databases, or historical analytics beyond reading existing files.
- ML-based summarization or insight generation — all highlights are rule-based.
- Editing, replaying, or interacting with the agents themselves (read-only).

## Architecture

**Approach:** normalized event pipeline behind a per-harness adapter trait, with a
simple threaded polling mechanism for tailing (no async runtime).

Every harness adapter does three things — *discover* sessions, *tail* a session, and
*parse* each raw record into a shared `Event`. Everything above the adapter (UI,
highlight engine, stats) consumes only normalized `Event`s and never knows which
harness produced them. Adding OpenCode later is one new adapter with zero UI changes.

### Module layout

```
atail/
├── src/
│   ├── main.rs              # CLI args (clap), terminal setup/teardown, run loop
│   ├── app.rs               # AppState: sessions, focus, scroll, filter mode, input handling
│   ├── event.rs             # Normalized Event enum + Annotation types (the core contract)
│   ├── sources/
│   │   ├── mod.rs           # `Source` trait: discover() + tail() + parse()
│   │   ├── claude.rs        # Claude Code adapter (~/.claude/projects/**/*.jsonl)
│   │   ├── codex.rs         # Codex adapter (~/.codex/sessions/YYYY/MM/DD/rollout-*.jsonl)
│   │   └── common_jsonl.rs  # shared line-tailer (offset tracking, partial-line handling)
│   ├── registry.rs          # session discovery/poll thread → SessionMeta list
│   ├── tailer.rs            # focused-session poll thread → normalized Events
│   ├── highlight.rs         # pure fns: &[Event] → Vec<Annotation> (errors/spikes/activity)
│   └── ui/
│       ├── mod.rs           # frame layout (sidebar + main + statusbar)
│       ├── sidebar.rs       # session list rendering
│       ├── feed.rs          # event feed rendering (roles, thinking, tools, callouts)
│       └── theme.rs         # colors/styles in one place
```

**Crates:** `ratatui` + `crossterm` (TUI), `serde` / `serde_json` (parsing),
`clap` (args), `dirs` (home paths), `anyhow` (errors). No async runtime —
`std::thread` + `std::sync::mpsc`.

The hard boundary is `event.rs`: adapters produce `Event`s; UI and `highlight.rs`
consume only `Event`s. Neither side knows the other's format.

## Normalized event model (core contract)

```rust
struct Record {
    ts: Option<DateTime>,
    session_id: SessionId,
    kind: Event,
    annotations: Vec<Annotation>,
}

enum Event {
    UserMessage { text: String },
    Assistant   { text: String, model: String },
    Thinking    { text: String },
    ToolCall    { id: String, name: String, summary: String },  // "Edit foo.rs", "Bash: cargo test"
    ToolResult  { id: String, ok: bool, summary: String },
    Usage       { input: u64, output: u64, cache_read: u64 },
    SessionMeta { cwd: String, model: String, source: Source },
    Unknown     { raw_type: String },                           // never crash on new record types
}

enum Annotation {
    Error,
    TokenSpike { tokens: u64 },
    FileTouched(String),
    CommandRun(String),
}
```

Each adapter implements `parse(line) -> Option<Record>`, mapping its raw JSON into
this model. Unknown record types become `Event::Unknown` rather than errors — both
harnesses move fast, so forward-compatibility is a requirement.

### Source format notes

- **Claude Code:** `~/.claude/projects/<cwd-dashed>/<session-id>.jsonl`, one
  append-only JSONL per session. Records carry `type` (user/assistant/system/…),
  message content blocks (text/thinking/tool_use/tool_result), `usage` on assistant
  messages, `model`, timestamps.
- **Codex:** `~/.codex/sessions/YYYY/MM/DD/rollout-<ts>-<uuid>.jsonl`, one
  append-only rollout JSONL per session with `session_meta`, `event_msg`, and
  conversation/tool/token records. Files can balloon to hundreds of MB–GBs.

Exact field mappings are pinned by fixture tests (see Testing) so format drift is
caught early.

## Data flow & concurrency

Two background threads, one mpsc channel each, into the UI thread:

1. **Registry thread** — every ~1s, each adapter's `discover()` stats its dir for
   session files and returns `SessionMeta { id, source, cwd, last_modified, size }`.
   Sends the merged, activity-sorted list to the app. Stat-only; no full reads.
2. **Tailer thread** — owns the *currently focused* session. Polls its file every
   ~150ms, reads bytes past the last offset, splits complete lines, parses each via
   the owning adapter, runs `highlight`, and sends `Record`s. On focus change, the
   app instructs it to switch files: reset offset, replay the whole file once to
   populate the feed, then tail.
3. **Main / UI thread** — `crossterm` event poll for keys plus draining both
   channels, updating `AppState`, redrawing at ~15–30fps only when state changed.

mpsc channels mean no shared locks; the UI never blocks on disk.

## UI layout

```
┌─ atail ────────────────────────────────────────────────────────────────────┐
│ Sessions (active) [a]ll/[h]ist     │  curative · claude-opus-4-8            │
│ ▸ ● curative      claude   12s ago │  ─────────────────────────────────────│
│   ● New project   codex    44s ago │  user  ▏ refactor the parser           │
│   ○ loco          claude   8m ago  │  ✻ thinking ▏ I'll start by reading…    │
│   ○ glados-mcp    claude   31m ago │  ⚙ Edit ▏ src/parser.rs                 │
│                                    │  ✓ result ▏ applied (3 hunks)          │
│                                    │  ⚙ Bash ▏ cargo test                   │
│                                    │  ✗ result ▏ exit 101 — 2 failed   ⚠ERR │
│                                    │  assistant ▏ The tests fail because…    │
│ ────────────────────────────────  │                                        │
│ ⬤ 4 active · 1 running             │                                        │
├────────────────────────────────────────────────────────────────────────────┤
│ ↑↓ select  ⏎ focus  a/h filter  ⎵ scroll  / search  q quit  │ ⬆14.2k ⬇3.1k ~$0.08 │
└────────────────────────────────────────────────────────────────────────────┘
```

- **Sidebar:** sessions sorted by activity. `●` active (recently written), `○` idle,
  `▸` focus. Header toggles active-only vs all-history (`a` / `h`).
- **Main pane:** scrollable normalized feed; each event type gets a distinct glyph +
  color. Auto-scrolls to bottom while live; manual scroll detaches until you jump
  back to bottom.
- **Callouts inline:** errors get a red `⚠ERR` tag, token spikes a `⚡` tag on the
  turn. `n` / `N` jump between flagged events.
- **Status bar (right):** running token totals + rough cost estimate for the focused
  session.
- **Long output handling:** tool outputs/results summarize to one or two lines by
  default; `enter` on a line expands it. Keeps the feed readable and handles
  multi-hundred-MB Codex rollouts gracefully.

### Keybindings (v1)

| Key      | Action                                  |
|----------|-----------------------------------------|
| `↑` / `↓`| select session in sidebar               |
| `⏎`      | focus selected session / expand line    |
| `a` / `h`| active-only / all-history filter        |
| `space`  | page scroll feed                        |
| `n` / `N`| next / prev flagged (callout) event     |
| `d`      | toggle file/command activity digest     |
| `/`      | search within focused feed              |
| `q`      | quit                                    |

## Highlight engine

Pure functions in `highlight.rs`, run over each new `Record` plus small rolling state
for spikes:

- **Errors & failures** → `ToolResult { ok: false }`, non-zero exit codes parsed from
  Bash summaries, error-shaped result payloads → `Annotation::Error`.
- **Token/cost spikes** → on each `Usage`, compare against a rolling baseline
  (>2× median of recent turns, or an absolute floor) → `Annotation::TokenSpike`. Also
  feeds the status-bar totals/cost estimate.
- **File & command activity** → `ToolCall` named {Edit, Write, MultiEdit, apply_patch}
  → `FileTouched(path)`; Bash/shell calls → `CommandRun(cmd)`. Powers the optional
  digest (`d`).

All rule-based, no ML, all unit-testable against fixture event sequences.

## Error handling & resilience

These are other people's fast-moving formats, so resilience is a first-class concern:

- Unparseable JSON line → skip + count, never crash. Surfaced as a small
  `⚠ N skipped` indicator, not a panic.
- Unknown record type → `Event::Unknown`, rendered as a dim one-liner.
- File truncated / rotated / shrunk (offset > size) → reset offset and re-read.
- Missing source dir (e.g. Codex not installed) → that adapter contributes nothing,
  silently.
- Terminal panic → a restore guard returns the terminal to a sane state so the user's
  shell is never left wrecked.

## Testing

- **Adapter unit tests:** recorded fixture lines (sanitized real samples) → assert
  normalized `Event`s. One fixture file per source.
- **Highlight unit tests:** hand-built `Event` sequences → assert expected
  `Annotation`s (error detection, spike threshold, file/command extraction).
- **Tailer test:** write lines to a temp file incrementally → assert it emits exactly
  the new `Record`s and handles partial trailing lines + truncation.
- **Render smoke test:** ratatui `TestBackend` — render a known feed to a buffer,
  assert key cells/styles (glyphs, error coloring).
- UI thread wiring stays thin so most logic is covered by fast, non-TUI tests.

## Open questions / future

- OpenCode adapter (directory-watch or SSE) once the core is proven.
- Optional `notify`-based / async tailing behind the same `Source` interface if
  polling latency ever matters.
- Pin exact source paths/formats to targeted harness versions before release, since
  all three projects move fast.
