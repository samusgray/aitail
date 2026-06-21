use crate::event::{truncate_detail, truncate_summary, Annotation, Event, Record, SessionId, Source};
use crate::sources::{Adapter, SessionMeta};
use serde_json::Value;
use std::path::PathBuf;

const EDIT_TOOLS: &[&str] = &["Edit", "Write", "MultiEdit", "NotebookEdit"];

pub struct ClaudeAdapter;

pub fn root() -> Option<PathBuf> {
    dirs::home_dir().map(|h| h.join(".claude").join("projects"))
}

/// Parse an ISO-8601 timestamp into epoch millis, best-effort (no chrono dep).
fn parse_ts(v: &Value) -> Option<i64> {
    // Claude writes RFC3339 like "2026-06-21T04:28:16.433Z". We only need a
    // monotonic-ish ordering key, so derive millis from the digits.
    let s = v.get("timestamp")?.as_str()?;
    iso_to_millis(s)
}

pub(crate) fn iso_to_millis(s: &str) -> Option<i64> {
    // Minimal RFC3339 → epoch millis without external crates.
    // Format: YYYY-MM-DDTHH:MM:SS(.fff)?Z
    let bytes = s.as_bytes();
    if s.len() < 19 || bytes[4] != b'-' {
        return None;
    }
    let year: i64 = s.get(0..4)?.parse().ok()?;
    let month: i64 = s.get(5..7)?.parse().ok()?;
    let day: i64 = s.get(8..10)?.parse().ok()?;
    let hour: i64 = s.get(11..13)?.parse().ok()?;
    let min: i64 = s.get(14..16)?.parse().ok()?;
    let sec: i64 = s.get(17..19)?.parse().ok()?;
    let millis: i64 = s.get(20..23).and_then(|m| m.parse().ok()).unwrap_or(0);
    // Days from civil (Howard Hinnant's algorithm).
    let y = if month <= 2 { year - 1 } else { year };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let doy = (153 * (if month > 2 { month - 3 } else { month + 9 }) + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146097 + doe - 719468;
    Some(((days * 24 + hour) * 3600 + min * 60 + sec) * 1000 + millis)
}

fn block_to_record(block: &Value, model: &str, sid: &SessionId, ts: Option<i64>) -> Option<Record> {
    let btype = block.get("type")?.as_str()?;
    match btype {
        "thinking" => {
            let text = block.get("thinking").and_then(Value::as_str).unwrap_or("");
            Some(Record::new(sid.clone(), ts, Event::Thinking { text: text.to_string() }))
        }
        "text" => {
            let text = block.get("text").and_then(Value::as_str).unwrap_or("");
            Some(Record::new(
                sid.clone(),
                ts,
                Event::Assistant { text: text.to_string(), model: model.to_string() },
            ))
        }
        "tool_use" => {
            let name = block.get("name").and_then(Value::as_str).unwrap_or("tool");
            let id = block.get("id").and_then(Value::as_str).unwrap_or("").to_string();
            let input = block.get("input").cloned().unwrap_or(Value::Null);
            let (summary, annotation) = summarize_tool(name, &input);
            let mut rec = Record::new(
                sid.clone(),
                ts,
                Event::ToolCall { id, name: name.to_string(), summary },
            );
            if let Some(a) = annotation {
                rec.annotations.push(a);
            }
            Some(rec)
        }
        "tool_result" => {
            let id = block.get("tool_use_id").and_then(Value::as_str).unwrap_or("").to_string();
            let ok = !block.get("is_error").and_then(Value::as_bool).unwrap_or(false);
            let content = match block.get("content") {
                Some(Value::String(s)) => s.clone(),
                Some(other) => other.to_string(),
                None => String::new(),
            };
            Some(Record::new(
                sid.clone(),
                ts,
                Event::ToolResult {
                    id,
                    ok,
                    summary: truncate_summary(&content, 200),
                    detail: truncate_detail(&content, 12, 2048),
                },
            ))
        }
        _ => None,
    }
}

/// Build a one-line tool summary and (optionally) a file/command annotation.
fn summarize_tool(name: &str, input: &Value) -> (String, Option<Annotation>) {
    if name == "Bash" {
        let cmd = input.get("command").and_then(Value::as_str).unwrap_or("");
        return (
            format!("Bash: {}", truncate_summary(cmd, 120)),
            (!cmd.is_empty()).then(|| Annotation::CommandRun(cmd.to_string())),
        );
    }
    if EDIT_TOOLS.contains(&name) {
        if let Some(path) = input.get("file_path").and_then(Value::as_str) {
            return (format!("{name} {path}"), Some(Annotation::FileTouched(path.to_string())));
        }
    }
    (name.to_string(), None)
}

impl Adapter for ClaudeAdapter {
    fn source(&self) -> Source {
        Source::Claude
    }

    fn discover(&self) -> Vec<SessionMeta> {
        let Some(root) = root() else { return vec![] };
        let mut out = Vec::new();
        let Ok(projects) = std::fs::read_dir(&root) else { return out };
        for project in projects.flatten() {
            let dir = project.path();
            if !dir.is_dir() {
                continue;
            }
            let cwd = dir
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("")
                .trim_start_matches('-')
                .replace('-', "/");
            let Ok(files) = std::fs::read_dir(&dir) else { continue };
            for file in files.flatten() {
                let path = file.path();
                if path.extension().and_then(|e| e.to_str()) != Some("jsonl") {
                    continue;
                }
                let Ok(meta) = file.metadata() else { continue };
                let id = path.file_stem().and_then(|s| s.to_str()).unwrap_or("").to_string();
                out.push(SessionMeta {
                    id,
                    source: Source::Claude,
                    path,
                    cwd: format!("/{cwd}"),
                    last_modified: meta.modified().unwrap_or(std::time::UNIX_EPOCH),
                    size: meta.len(),
                    model: None,
                    tokens_in: 0,
                    tokens_out: 0,
                    cost: 0.0,
                    context_pct: None,
                    project: None,
                    live: false,
                    cwd_exists: true,
                });
            }
        }
        out
    }

    fn parse(&self, line: &str, sid: &SessionId) -> Vec<Record> {
        let Ok(v) = serde_json::from_str::<Value>(line) else { return vec![] };
        let ts = parse_ts(&v);
        let rtype = v.get("type").and_then(Value::as_str).unwrap_or("");
        match rtype {
            "assistant" => {
                let msg = v.get("message").cloned().unwrap_or(Value::Null);
                let model = msg.get("model").and_then(Value::as_str).unwrap_or("");
                let mut recs = Vec::new();
                if let Some(content) = msg.get("content").and_then(Value::as_array) {
                    for block in content {
                        if let Some(r) = block_to_record(block, model, sid, ts) {
                            recs.push(r);
                        }
                    }
                }
                if let Some(usage) = msg.get("usage") {
                    recs.push(Record::new(
                        sid.clone(),
                        ts,
                        Event::Usage {
                            input: usage.get("input_tokens").and_then(Value::as_u64).unwrap_or(0),
                            output: usage.get("output_tokens").and_then(Value::as_u64).unwrap_or(0),
                            cache_read: usage
                                .get("cache_read_input_tokens")
                                .and_then(Value::as_u64)
                                .unwrap_or(0),
                        },
                    ));
                }
                recs
            }
            "user" => {
                let content = v.get("message").and_then(|m| m.get("content"));
                match content {
                    Some(Value::String(s)) => {
                        vec![Record::new(sid.clone(), ts, Event::UserMessage { text: s.clone() })]
                    }
                    Some(Value::Array(blocks)) => blocks
                        .iter()
                        .filter_map(|b| block_to_record(b, "", sid, ts))
                        .collect(),
                    _ => vec![],
                }
            }
            "" => vec![],
            other => {
                vec![Record::new(sid.clone(), ts, Event::Unknown { raw_type: other.to_string() })]
            }
        }
    }

    fn session_stats(&self, path: &std::path::Path) -> crate::sources::SessionStats {
        // NOTE: Claude Code logs per-turn usage with no cumulative session total,
        // so tokens_in/tokens_out below reflect only the LATEST assistant turn.
        // The sidebar token count and cost for Claude sessions therefore
        // undercount the true session total — a documented approximation.
        let lines = crate::sources::tail_lines(path, 65_536);
        let mut model: Option<String> = None;
        let mut tokens_in: u64 = 0;
        let mut tokens_out: u64 = 0;
        let mut cwd: Option<String> = None;

        for line in lines {
            if let Ok(v) = serde_json::from_str::<Value>(&line) {
                if let Some(c) = v.get("cwd").and_then(Value::as_str) {
                    cwd = Some(c.to_string());
                }
                if v.get("type").and_then(Value::as_str) == Some("assistant") {
                    if let Some(msg) = v.get("message") {
                        if let Some(m) = msg.get("model").and_then(Value::as_str) {
                            model = Some(m.to_string());
                        }
                        if let Some(usage) = msg.get("usage") {
                            tokens_in = usage.get("input_tokens").and_then(Value::as_u64).unwrap_or(0);
                            tokens_out = usage.get("output_tokens").and_then(Value::as_u64).unwrap_or(0);
                        }
                    }
                }
            }
        }

        let context_window = model.as_ref().map(|m| crate::pricing::lookup(m).context_window);
        crate::sources::SessionStats { model, tokens_in, tokens_out, context_window, cwd }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::event::{Annotation, Event};

    fn parse(line: &str) -> Vec<Record> {
        ClaudeAdapter.parse(line, &"sess".to_string())
    }

    #[test]
    fn parses_user_string_message() {
        let line = r#"{"type":"user","timestamp":"2026-06-21T04:28:16.433Z","message":{"role":"user","content":"hello there"}}"#;
        let recs = parse(line);
        assert_eq!(recs.len(), 1);
        match &recs[0].kind {
            Event::UserMessage { text } => assert_eq!(text, "hello there"),
            other => panic!("expected UserMessage, got {other:?}"),
        }
    }

    #[test]
    fn parses_assistant_thinking_tooluse_and_usage() {
        let line = r#"{"type":"assistant","message":{"model":"claude-opus-4-8","usage":{"input_tokens":6178,"output_tokens":350,"cache_read_input_tokens":15840},"content":[{"type":"thinking","thinking":"let me look"},{"type":"tool_use","id":"t1","name":"Edit","input":{"file_path":"src/parser.rs"}}]}}"#;
        let recs = parse(line);
        let kinds: Vec<&Event> = recs.iter().map(|r| &r.kind).collect();
        assert!(matches!(kinds[0], Event::Thinking { .. }));
        assert!(matches!(kinds[1], Event::ToolCall { name, .. } if name == "Edit"));
        assert!(matches!(kinds.last().unwrap(), Event::Usage { input: 6178, output: 350, cache_read: 15840 }));
        // Edit attaches a FileTouched annotation on the tool call record.
        assert!(recs[1].annotations.contains(&Annotation::FileTouched("src/parser.rs".to_string())));
    }

    #[test]
    fn parses_bash_tooluse_as_command() {
        let line = r#"{"type":"assistant","message":{"model":"m","content":[{"type":"tool_use","id":"t2","name":"Bash","input":{"command":"cargo test","description":"run tests"}}]}}"#;
        let recs = parse(line);
        match &recs[0].kind {
            Event::ToolCall { name, summary, .. } => {
                assert_eq!(name, "Bash");
                assert!(summary.contains("cargo test"));
            }
            other => panic!("expected ToolCall, got {other:?}"),
        }
        assert!(recs[0].annotations.contains(&Annotation::CommandRun("cargo test".to_string())));
    }

    #[test]
    fn parses_error_tool_result() {
        let line = r#"{"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"t2","is_error":true,"content":"exit 101"}]}}"#;
        let recs = parse(line);
        match &recs[0].kind {
            Event::ToolResult { ok, .. } => assert!(!ok),
            other => panic!("expected ToolResult, got {other:?}"),
        }
    }

    #[test]
    fn unknown_type_maps_to_unknown() {
        let recs = parse(r#"{"type":"file-history-snapshot"}"#);
        assert!(matches!(recs[0].kind, Event::Unknown { .. }));
    }

    #[test]
    fn garbage_line_yields_nothing() {
        assert!(parse("not json at all").is_empty());
    }

    #[test]
    fn session_stats_reads_latest_usage_and_model() {
        let mut p = std::env::temp_dir();
        p.push(format!("aitail_claude_stats_{}.jsonl", std::process::id()));
        let _ = std::fs::remove_file(&p);
        std::fs::write(&p,
            "{\"type\":\"assistant\",\"message\":{\"model\":\"claude-sonnet-4-5\",\"usage\":{\"input_tokens\":1000,\"output_tokens\":100}}}\n\
             {\"type\":\"assistant\",\"message\":{\"model\":\"claude-sonnet-4-5\",\"usage\":{\"input_tokens\":48200,\"output_tokens\":12100}}}\n").unwrap();
        let s = ClaudeAdapter.session_stats(&p);
        assert_eq!(s.model.as_deref(), Some("claude-sonnet-4-5"));
        assert_eq!(s.tokens_in, 48200);  // latest turn's input ≈ context size
        assert_eq!(s.tokens_out, 12100);
        std::fs::remove_file(&p).unwrap();
    }
}
