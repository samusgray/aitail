//! Truthful "is an agent running right now?" signal, sampled from each agent's
//! own process/state stores rather than guessed from file mtimes:
//!
//! - Claude: `~/.claude/sessions/<pid>.json` carries `{sessionId, status, pid}`.
//!   A session is live when `status == "busy"` AND its pid is alive.
//! - Codex: `~/.codex/process_manager/chat_processes.json` lists tool processes
//!   with `{conversationId, osPid}`. A conversation is live when it has an
//!   alive `osPid`.
//!
//! For live sessions we also resolve the process's REAL working directory via
//! `lsof`, which reflects a repo renamed/moved mid-session — the recorded cwd in
//! the journal is frozen at session start and can be stale.

use crate::event::Source;
use serde_json::Value;
use std::collections::HashMap;

#[derive(Default, Clone, Debug)]
pub struct Liveness {
    // id -> the live process's real cwd (None if it couldn't be resolved).
    claude: HashMap<String, Option<String>>,
    codex: HashMap<String, Option<String>>,
}

impl Liveness {
    /// Build directly from known-live ids + real cwds (used in tests).
    #[cfg(test)]
    pub fn from_parts(
        claude: HashMap<String, Option<String>>,
        codex: HashMap<String, Option<String>>,
    ) -> Self {
        Liveness { claude, codex }
    }

    fn map(&self, source: Source) -> &HashMap<String, Option<String>> {
        match source {
            Source::Claude => &self.claude,
            Source::Codex => &self.codex,
        }
    }

    pub fn is_live(&self, source: Source, id: &str) -> bool {
        self.map(source).contains_key(id)
    }

    /// The live process's real working directory, when resolved.
    pub fn live_cwd(&self, source: Source, id: &str) -> Option<&str> {
        self.map(source).get(id).and_then(|o| o.as_deref())
    }

    /// Sample current liveness from the agents' on-disk state stores.
    pub fn sample() -> Self {
        let Some(home) = dirs::home_dir() else { return Self::default() };

        // Collect (id, pid) candidates, verify pids, then resolve real cwds.
        let mut claude: Vec<(String, u32)> = Vec::new();
        if let Ok(entries) = std::fs::read_dir(home.join(".claude").join("sessions")) {
            for e in entries.flatten() {
                let Ok(txt) = std::fs::read_to_string(e.path()) else { continue };
                let Ok(v) = serde_json::from_str::<Value>(&txt) else { continue };
                if v.get("status").and_then(Value::as_str) != Some("busy") {
                    continue;
                }
                if let (Some(sid), Some(pid)) = (
                    v.get("sessionId").and_then(Value::as_str),
                    v.get("pid").and_then(Value::as_u64),
                ) {
                    claude.push((sid.to_string(), pid as u32));
                }
            }
        }

        let mut codex: Vec<(String, u32)> = Vec::new();
        let pm = home.join(".codex").join("process_manager").join("chat_processes.json");
        if let Ok(txt) = std::fs::read_to_string(pm) {
            if let Ok(Value::Array(rows)) = serde_json::from_str::<Value>(&txt) {
                for r in rows {
                    if let (Some(conv), Some(pid)) = (
                        r.get("conversationId").and_then(Value::as_str),
                        r.get("osPid").and_then(Value::as_u64),
                    ) {
                        codex.push((conv.to_string(), pid as u32));
                    }
                }
            }
        }

        let resolve = |cands: Vec<(String, u32)>| -> HashMap<String, Option<String>> {
            cands
                .into_iter()
                .filter(|(_, p)| pid_alive(*p))
                .map(|(id, p)| (id, process_cwd(p)))
                .collect()
        };

        Liveness { claude: resolve(claude), codex: resolve(codex) }
    }
}

/// True when `pid` names a live process we could signal. `kill -0` sends no
/// signal; it just succeeds when the process exists and errors otherwise. This
/// is portable (macOS/Linux) and robust — a single garbage/out-of-range pid is
/// reported dead instead of poisoning a batch query the way `ps -p` does.
fn pid_alive(pid: u32) -> bool {
    std::process::Command::new("kill")
        .args(["-0", &pid.to_string()])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

/// The current working directory of `pid` via `lsof`, which resolves the live
/// inode — so a directory renamed after the process started reports the NEW
/// path. `None` when lsof is unavailable or the cwd can't be read.
fn process_cwd(pid: u32) -> Option<String> {
    let out = std::process::Command::new("lsof")
        .args(["-a", "-p", &pid.to_string(), "-d", "cwd", "-Fn"])
        .output()
        .ok()?;
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .find_map(|l| l.strip_prefix('n').map(str::to_string))
        .filter(|s| !s.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn is_live_and_live_cwd_match_by_source() {
        let l = Liveness::from_parts(
            HashMap::from([("claude-a".to_string(), Some("/repo/foo".to_string()))]),
            HashMap::from([("codex-x".to_string(), None)]),
        );
        assert!(l.is_live(Source::Claude, "claude-a"));
        assert!(!l.is_live(Source::Claude, "codex-x")); // cross-source must not match
        assert_eq!(l.live_cwd(Source::Claude, "claude-a"), Some("/repo/foo"));
        assert!(l.is_live(Source::Codex, "codex-x"));
        assert_eq!(l.live_cwd(Source::Codex, "codex-x"), None); // live but cwd unresolved
        assert!(!l.is_live(Source::Codex, "nope"));
    }

    #[test]
    fn pid_alive_for_self_not_for_bogus() {
        assert!(pid_alive(std::process::id()), "our own pid must be alive");
        assert!(!pid_alive(999_999_999), "an out-of-range pid must read as dead");
    }

    #[test]
    fn process_cwd_of_self_is_a_real_dir() {
        // Best-effort: where lsof exists, our own cwd should resolve to a real
        // directory. Skip silently if lsof isn't available in this environment.
        if let Some(cwd) = process_cwd(std::process::id()) {
            assert!(std::path::Path::new(&cwd).is_dir(), "resolved cwd should exist: {cwd}");
        }
    }
}
