use crate::event::{truncate_detail, truncate_summary, Annotation, Event, Record, SessionId, Source};
use crate::sources::{Adapter, SessionMeta};
use serde_json::Value;
use std::path::PathBuf;

pub struct CodexAdapter;

pub fn root() -> Option<PathBuf> {
    dirs::home_dir().map(|h| h.join(".codex").join("sessions"))
}

fn iso_ts(v: &Value) -> Option<i64> {
    crate::sources::claude_ts(v.get("timestamp")?.as_str()?)
}

/// Join the `output_text` chunks of a Codex message content array.
fn join_text(content: &Value) -> String {
    content
        .as_array()
        .map(|blocks| {
            blocks
                .iter()
                .filter_map(|b| b.get("text").and_then(Value::as_str))
                .collect::<Vec<_>>()
                .join("")
        })
        .unwrap_or_default()
}

/// Extract a command string from a function_call arguments blob, if present.
fn command_from_args(args: &str) -> Option<String> {
    let v: Value = serde_json::from_str(args).ok()?;
    v.get("cmd")
        .or_else(|| v.get("command"))
        .and_then(|c| match c {
            Value::String(s) => Some(s.clone()),
            Value::Array(a) => Some(
                a.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(" "),
            ),
            _ => None,
        })
}

impl Adapter for CodexAdapter {
    fn source(&self) -> Source {
        Source::Codex
    }

    fn discover(&self) -> Vec<SessionMeta> {
        let Some(root) = root() else { return vec![] };
        let mut out = Vec::new();
        // Walk YYYY/MM/DD/rollout-*.jsonl (3 levels deep), depth-limited.
        let mut stack = vec![(root, 0u8)];
        while let Some((dir, depth)) = stack.pop() {
            let Ok(entries) = std::fs::read_dir(&dir) else { continue };
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir() && depth < 3 {
                    stack.push((path, depth + 1));
                } else if path.extension().and_then(|e| e.to_str()) == Some("jsonl") {
                    let Ok(meta) = entry.metadata() else { continue };
                    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("");
                    // id is the trailing uuid of rollout-<ts>-<uuid>
                    let id = stem.rsplit('-').take(5).collect::<Vec<_>>();
                    let id = id.into_iter().rev().collect::<Vec<_>>().join("-");
                    out.push(SessionMeta {
                        id,
                        source: Source::Codex,
                        path,
                        cwd: String::new(), // filled from session_meta when tailed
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
        }
        out
    }

    fn parse(&self, line: &str, sid: &SessionId) -> Vec<Record> {
        let Ok(v) = serde_json::from_str::<Value>(line) else { return vec![] };
        let ts = iso_ts(&v);
        let rtype = v.get("type").and_then(Value::as_str).unwrap_or("");
        let payload = v.get("payload").cloned().unwrap_or(Value::Null);
        let ptype = payload.get("type").and_then(Value::as_str).unwrap_or("");

        let mk = |kind| vec![Record::new(sid.clone(), ts, kind)];

        match (rtype, ptype) {
            ("event_msg", "user_message") => {
                let text = payload
                    .get("message")
                    .or_else(|| payload.get("text"))
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                mk(Event::UserMessage { text })
            }
            ("response_item", "message") => {
                if payload.get("role").and_then(Value::as_str) != Some("assistant") {
                    return vec![]; // dedup: ignore developer/user role items
                }
                let text = join_text(payload.get("content").unwrap_or(&Value::Null));
                mk(Event::Assistant { text, model: String::new() })
            }
            ("response_item", "reasoning") => {
                let summary = payload
                    .get("summary")
                    .and_then(Value::as_array)
                    .map(|a| {
                        a.iter()
                            .filter_map(|s| s.get("text").and_then(Value::as_str).or_else(|| s.as_str()))
                            .collect::<Vec<_>>()
                            .join(" ")
                    })
                    .unwrap_or_default();
                if summary.trim().is_empty() {
                    return vec![]; // reasoning is usually encrypted/empty
                }
                mk(Event::Thinking { text: summary })
            }
            ("response_item", "function_call") | ("response_item", "custom_tool_call") => {
                let name = payload.get("name").and_then(Value::as_str).unwrap_or("tool").to_string();
                let id = payload.get("call_id").and_then(Value::as_str).unwrap_or("").to_string();
                let raw = payload
                    .get("arguments")
                    .or_else(|| payload.get("input"))
                    .and_then(Value::as_str)
                    .unwrap_or("");
                let cmd = command_from_args(raw);
                let summary = match &cmd {
                    Some(c) => format!("{name}: {}", truncate_summary(c, 120)),
                    None => format!("{name} {}", truncate_summary(raw, 100)),
                };
                let mut rec = Record::new(sid.clone(), ts, Event::ToolCall { id, name, summary });
                if let Some(c) = cmd {
                    rec.annotations.push(Annotation::CommandRun(c));
                }
                vec![rec]
            }
            ("response_item", "function_call_output")
            | ("response_item", "custom_tool_call_output") => {
                let id = payload.get("call_id").and_then(Value::as_str).unwrap_or("").to_string();
                let output = payload.get("output").and_then(Value::as_str).unwrap_or("");
                let ok = !output.contains("Process exited with code ")
                    || output.contains("Process exited with code 0\n");
                mk(Event::ToolResult {
                    id,
                    ok,
                    summary: truncate_summary(output, 200),
                    detail: truncate_detail(output, 12, 2048),
                })
            }
            ("event_msg", "patch_apply_end") => {
                let ok = payload.get("success").and_then(Value::as_bool).unwrap_or(true);
                let id = payload.get("call_id").and_then(Value::as_str).unwrap_or("").to_string();
                let files: Vec<String> = payload
                    .get("changes")
                    .and_then(Value::as_object)
                    .map(|m| m.keys().cloned().collect())
                    .unwrap_or_default();
                let joined = files.join(", ");
                let summary = format!("patch: {}", truncate_summary(&joined, 160));
                let detail = summary.clone();
                let mut rec = Record::new(sid.clone(), ts, Event::ToolResult { id, ok, summary, detail });
                for f in files {
                    rec.annotations.push(Annotation::FileTouched(f));
                }
                vec![rec]
            }
            ("event_msg", "token_count") => {
                let u = payload.get("info").and_then(|i| i.get("last_token_usage"));
                let g = |k: &str| u.and_then(|u| u.get(k)).and_then(Value::as_u64).unwrap_or(0);
                mk(Event::Usage {
                    input: g("input_tokens"),
                    output: g("output_tokens"),
                    cache_read: g("cached_input_tokens"),
                })
            }
            ("session_meta", _) => {
                let cwd = payload.get("cwd").and_then(Value::as_str).unwrap_or("").to_string();
                mk(Event::SessionMeta { cwd, model: String::new(), source: Source::Codex })
            }
            // Streamed dupes / noise we deliberately drop:
            ("event_msg", "agent_message") => vec![],
            ("", _) => vec![],
            (_, "") => vec![Record::new(sid.clone(), ts, Event::Unknown { raw_type: rtype.to_string() })],
            (_, other) => vec![Record::new(sid.clone(), ts, Event::Unknown { raw_type: other.to_string() })],
        }
    }

    fn session_stats(&self, path: &std::path::Path) -> crate::sources::SessionStats {
        // cwd/model live in `session_meta`/`turn_context` at the head; cumulative
        // tokens live in the last `token_count` at the tail — so scan both ends.
        let mut lines = crate::sources::head_lines(path, 65_536);
        lines.extend(crate::sources::tail_lines(path, 65_536));
        let mut model: Option<String> = None;
        let mut tokens_in: u64 = 0;
        let mut tokens_out: u64 = 0;
        let mut context_window: Option<u64> = None;
        let mut cwd: Option<String> = None;

        for line in lines {
            if let Ok(v) = serde_json::from_str::<Value>(&line) {
                let rtype = v.get("type").and_then(Value::as_str).unwrap_or("");
                let payload = v.get("payload").cloned().unwrap_or(Value::Null);

                match rtype {
                    "session_meta" | "turn_context" => {
                        if let Some(m) = payload.get("model").and_then(Value::as_str) {
                            model = Some(m.to_string());
                        }
                        if let Some(c) = payload.get("cwd").and_then(Value::as_str) {
                            cwd = Some(c.to_string());
                        }
                    }
                    "event_msg"
                        if payload.get("type").and_then(Value::as_str) == Some("token_count") =>
                    {
                        if let Some(info) = payload.get("info") {
                            if let Some(usage) = info.get("total_token_usage") {
                                tokens_in = usage.get("input_tokens").and_then(Value::as_u64).unwrap_or(0);
                                tokens_out = usage.get("output_tokens").and_then(Value::as_u64).unwrap_or(0);
                            }
                            context_window = info.get("model_context_window").and_then(Value::as_u64);
                        }
                    }
                    _ => {}
                }
            }
        }

        crate::sources::SessionStats { model, tokens_in, tokens_out, context_window, cwd }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::event::{Annotation, Event};

    fn parse(line: &str) -> Vec<Record> {
        CodexAdapter.parse(line, &"sess".to_string())
    }

    #[test]
    fn parses_user_message_event() {
        let line = r#"{"timestamp":"2026-06-21T04:28:16.433Z","type":"event_msg","payload":{"type":"user_message","message":"refactor the parser"}}"#;
        match &parse(line)[0].kind {
            Event::UserMessage { text } => assert_eq!(text, "refactor the parser"),
            other => panic!("got {other:?}"),
        }
    }

    #[test]
    fn parses_assistant_message_item() {
        let line = r#"{"type":"response_item","payload":{"type":"message","role":"assistant","content":[{"type":"output_text","text":"done"}]}}"#;
        match &parse(line)[0].kind {
            Event::Assistant { text, .. } => assert_eq!(text, "done"),
            other => panic!("got {other:?}"),
        }
    }

    #[test]
    fn ignores_developer_and_user_role_items() {
        let dev = r#"{"type":"response_item","payload":{"type":"message","role":"developer","content":[{"type":"input_text","text":"sys"}]}}"#;
        let usr = r#"{"type":"response_item","payload":{"type":"message","role":"user","content":[{"type":"input_text","text":"ctx"}]}}"#;
        assert!(parse(dev).is_empty());
        assert!(parse(usr).is_empty());
    }

    #[test]
    fn ignores_agent_message_to_avoid_dupes() {
        let line = r#"{"type":"event_msg","payload":{"type":"agent_message","phase":"commentary","message":"thinking out loud"}}"#;
        assert!(parse(line).is_empty());
    }

    #[test]
    fn parses_function_call_and_output() {
        let call = r#"{"type":"response_item","payload":{"type":"function_call","name":"exec_command","call_id":"c1","arguments":"{\"cmd\":\"cargo test\"}"}}"#;
        let recs = parse(call);
        match &recs[0].kind {
            Event::ToolCall { name, summary, .. } => {
                assert_eq!(name, "exec_command");
                assert!(summary.contains("cargo test"));
            }
            other => panic!("got {other:?}"),
        }
        assert!(recs[0].annotations.contains(&Annotation::CommandRun("cargo test".to_string())));

        let out = r#"{"type":"response_item","payload":{"type":"function_call_output","call_id":"c1","output":"Process exited with code 101\nboom"}}"#;
        match &parse(out)[0].kind {
            Event::ToolResult { ok, .. } => assert!(!ok),
            other => panic!("got {other:?}"),
        }
    }

    #[test]
    fn parses_patch_apply_as_file_activity() {
        let line = r#"{"type":"event_msg","payload":{"type":"patch_apply_end","success":true,"call_id":"p1","changes":{"/tmp/foo.rs":{}}}}"#;
        let recs = parse(line);
        assert!(recs[0].annotations.contains(&Annotation::FileTouched("/tmp/foo.rs".to_string())));
        assert!(matches!(recs[0].kind, Event::ToolResult { ok: true, .. }));
    }

    #[test]
    fn parses_token_count() {
        let line = r#"{"type":"event_msg","payload":{"type":"token_count","info":{"last_token_usage":{"input_tokens":17393,"output_tokens":208,"cached_input_tokens":11136}}}}"#;
        match &parse(line)[0].kind {
            Event::Usage { input, output, cache_read } => {
                assert_eq!((*input, *output, *cache_read), (17393, 208, 11136));
            }
            other => panic!("got {other:?}"),
        }
    }

    #[test]
    fn skips_empty_reasoning() {
        let line = r#"{"type":"response_item","payload":{"type":"reasoning","summary":[]}}"#;
        assert!(parse(line).is_empty());
    }

    #[test]
    fn garbage_yields_nothing() {
        assert!(parse("xyz").is_empty());
    }

    #[test]
    fn session_stats_reads_total_usage_and_model() {
        let mut p = std::env::temp_dir();
        p.push(format!("aitail_codex_stats_{}.jsonl", std::process::id()));
        let _ = std::fs::remove_file(&p);
        std::fs::write(&p,
            "{\"type\":\"turn_context\",\"payload\":{\"model\":\"gpt-5-codex\",\"cwd\":\"/w\"}}\n\
             {\"type\":\"event_msg\",\"payload\":{\"type\":\"token_count\",\"info\":{\"total_token_usage\":{\"input_tokens\":48200,\"output_tokens\":12100},\"model_context_window\":258400}}}\n").unwrap();
        let s = CodexAdapter.session_stats(&p);
        assert_eq!(s.model.as_deref(), Some("gpt-5-codex"));
        assert_eq!(s.tokens_in, 48200);   // Codex stores a cumulative total
        assert_eq!(s.tokens_out, 12100);
        assert_eq!(s.context_window, Some(258400));
        std::fs::remove_file(&p).unwrap();
    }
}
