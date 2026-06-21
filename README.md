# aitail

A terminal UI that tails the logs your coding agents leave behind — **Claude Code** and
**Codex** — and renders them as a clean, live, readable feed. Think `tail -f` for your
agent sessions, with a master-detail layout, per-session token/cost stats, error and
token-spike call-outs, and themes.

Built with [ratatui](https://ratatui.rs). No agent is contacted and nothing is sent
anywhere — aitail only reads the session transcripts already on your disk.

```
┌─ Sessions ───────────────┬─ aitail ──────────────────────────────────────────────┐
│ ● api-gateway       2s   │  api-gateway  claude-sonnet-4-5 · claude-code         │
│   sonnet-4.5 · 48.2k ·…  │  › you   refactor the auth middleware                 │
│ ● web-dashboard     16s  │  ✻ thinking  I'll start by reading the token check…   │
│   sonnet-4.5 · 31.7k ·…  │  ⚙ Grep  "verifyToken(" · 3 matches                   │
│ ○ auth-service      4m   │  ⚙ Edit  src/middleware/auth.ts                       │
│   gpt-5 · 92.1k · $1.42  │  ↳ Applied 1 edit · +6 -3                             │
│ …                        │  ⚙ Bash  npm run test:auth                            │
│ [a] active      3 ● live │  ↳ ✗ exit 101 — 2 failed                       ⚠ ERR  │
└──────────────────────────┴──────────────────────────────────────────────────────┘
 ↑↓ select  ⏎ focus  j/k scroll  a filter  t theme   tokens ↑48.2k ↓12.1k ctx 71% ~$0.34
```

Not sure what it looks like with live data? Run `aitail --demo` — it streams a fake but
realistic set of sessions so you can try the whole UI without any real logs.

## Features

- **Live feed** of a focused agent session: user/assistant messages, thinking, tool
  calls, and tool results, formatted for reading instead of raw JSONL.
- **Master-detail layout** — a sidebar of sessions (project name, model, tokens, cost,
  relative time, live/idle dot) and a feed pane for the focused session.
- **Call-outs** — failed tool results get a red `⚠ ERR` badge and tinted panel; unusually
  large turns get a `⚡` token-spike badge.
- **Per-session stats** — running token totals, a rough cost estimate, and context-window
  usage in the status bar.
- **Filtering** — cycle the sidebar between **live** (writing right now), **active**
  (recent), and **all** sessions.
- **Themes** — `midnight` (GitHub Dark High Contrast) and `daylight` (GitHub Light High
  Contrast); cycle with `t`.
- **Resilient** — never crashes on malformed/unknown records, tails huge logs without
  loading them entirely into memory, and restores your terminal cleanly on exit.

## Supported sources

| Agent | Where aitail reads | Status |
|-------|-------------------|--------|
| Claude Code | `~/.claude/projects/<project>/<session>.jsonl` | ✅ supported |
| Codex CLI | `~/.codex/sessions/YYYY/MM/DD/rollout-*.jsonl` | ✅ supported |
| OpenCode | split JSON / server SSE | 🚧 planned |

If a source directory doesn't exist (e.g. you don't use Codex), aitail simply shows
nothing for it.

## Install

Requires a [Rust toolchain](https://rustup.rs) (edition 2021).

```bash
git clone <your-fork-url> aitail
cd aitail
cargo build --release
# binary at ./target/release/aitail
```

Install it on your `PATH`:

```bash
cargo install --path .
aitail
```

## Usage

```bash
aitail                          # tail your real Claude Code + Codex sessions
aitail --demo                   # fake, looping, realtime demo data (no real logs)
aitail --active-window-secs 600 # treat sessions written in the last 10 min as "active"
aitail --help
```

On launch the sidebar lists your sessions, most-recently-active first. Select one and
press `⏎` to focus it; its feed streams live. Press `q` to quit.

### Keybindings

| Key | Action |
|-----|--------|
| `↑` / `↓` | move the session selection |
| `⏎` | focus the selected session (start tailing it) |
| `j` / `k` | scroll the feed down / up one line |
| `PageDown` / `Space` / `PageUp` | scroll the feed by a page |
| `g` / `Home` | jump to the top of the feed |
| `G` / `End` | jump to the bottom (resume live-follow) |
| `a` | cycle filter: live → active → all |
| `t` | cycle theme: midnight ↔ daylight |
| `n` / `N` | jump to next / previous flagged event (errors, spikes) |
| `q` / `Esc` | quit |

While following, the feed stays pinned to the newest event; scrolling up detaches
follow so the view holds still, and `G` snaps back to live.

## How it works

Each agent has a small **adapter** that knows how to discover its sessions and parse its
log records into one shared, normalized event model. Everything above the adapter — the
UI, the highlight rules, the stats — only ever sees normalized events and never the raw
formats, so adding a new agent is one new adapter. Two background threads (a session
discovery poller and a tailer that follows the focused file) feed the UI over channels;
there's no async runtime.

## Privacy

aitail is read-only and local. It opens the transcript files your agents already write
under your home directory and renders them. It never contacts the agents, the model
providers, or any network service.

## License

[MIT](LICENSE).
