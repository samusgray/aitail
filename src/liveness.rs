//! Truthful "is an agent running right now?" signal, sampled from each agent's
//! own process/state stores rather than guessed from file mtimes:
//!
//! - Claude: `~/.claude/sessions/<pid>.json` carries `{sessionId, status, pid}`.
//!   A session is live when `status == "busy"` AND its pid is alive.
//! - Codex: `~/.codex/process_manager/chat_processes.json` lists tool processes
//!   with `{conversationId, osPid}`. A conversation is live when it has an
//!   alive `osPid`.

use crate::event::Source;
use serde_json::Value;
use std::collections::HashSet;

#[derive(Default, Clone, Debug)]
pub struct Liveness {
    claude: HashSet<String>, // live Claude sessionIds
    codex: HashSet<String>,  // live Codex conversationIds
}

impl Liveness {
    /// Build directly from known-live ids (used in tests).
    #[cfg(test)]
    pub fn from_parts(claude: HashSet<String>, codex: HashSet<String>) -> Self {
        Liveness { claude, codex }
    }

    pub fn is_live(&self, source: Source, id: &str) -> bool {
        match source {
            Source::Claude => self.claude.contains(id),
            Source::Codex => self.codex.contains(id),
        }
    }

    /// Sample current liveness from the agents' on-disk state stores.
    pub fn sample() -> Self {
        let Some(home) = dirs::home_dir() else { return Self::default() };

        // Collect (id, pid) candidates, then verify all pids in one `ps` call.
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

        let pids: Vec<u32> = claude.iter().chain(codex.iter()).map(|(_, p)| *p).collect();
        let alive = alive_pids(&pids);

        Liveness {
            claude: claude.into_iter().filter(|(_, p)| alive.contains(p)).map(|(s, _)| s).collect(),
            codex: codex.into_iter().filter(|(_, p)| alive.contains(p)).map(|(c, _)| c).collect(),
        }
    }
}

/// Subset of `pids` that are alive right now. Uses `kill -0` per pid: it's
/// portable (macOS/Linux) and robust — a single garbage/out-of-range pid is
/// just reported dead instead of poisoning a batch query the way `ps -p` does.
fn alive_pids(pids: &[u32]) -> HashSet<u32> {
    pids.iter().copied().filter(|&p| pid_alive(p)).collect()
}

/// True when `pid` names a live process we could signal. `kill -0` sends no
/// signal; it just succeeds when the process exists and errors otherwise.
fn pid_alive(pid: u32) -> bool {
    std::process::Command::new("kill")
        .args(["-0", &pid.to_string()])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn is_live_matches_by_source_and_id() {
        let l = Liveness::from_parts(
            HashSet::from(["claude-a".to_string()]),
            HashSet::from(["codex-x".to_string()]),
        );
        assert!(l.is_live(Source::Claude, "claude-a"));
        assert!(!l.is_live(Source::Claude, "codex-x")); // cross-source must not match
        assert!(l.is_live(Source::Codex, "codex-x"));
        assert!(!l.is_live(Source::Codex, "nope"));
    }

    #[test]
    fn alive_pids_includes_this_process() {
        let me = std::process::id();
        let alive = alive_pids(&[me, 999_999_999]);
        assert!(alive.contains(&me), "our own pid must be reported alive");
        assert!(!alive.contains(&999_999_999), "a bogus pid must not be alive");
    }
}
