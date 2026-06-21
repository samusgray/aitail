use crate::event::{Record, SessionId};
use crate::highlight::Highlighter;
use crate::sources::common_jsonl::LineTailer;
use crate::sources::{Adapter, SessionMeta};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;
use std::time::Duration;

/// On focus, load at most this many trailing bytes of the session log so we
/// show recent history without reading multi-GB files into memory.
const FOCUS_TAIL_BYTES: u64 = 1_048_576; // 1 MiB

pub enum TailCmd {
    Focus(SessionMeta),
}

pub enum TailEvent {
    Cleared,
    Record(Box<Record>),
}

/// Parse each line via the adapter, then let the highlighter append annotations.
pub fn process_lines(
    adapter: &dyn Adapter,
    hl: &mut Highlighter,
    sid: &SessionId,
    lines: &[String],
) -> Vec<Record> {
    let mut out = Vec::new();
    for line in lines {
        for mut rec in adapter.parse(line, sid) {
            rec.annotations.extend(hl.annotate(&rec.kind));
            out.push(rec);
        }
    }
    out
}

fn adapter_for<'a>(
    adapters: &'a [Box<dyn Adapter>],
    meta: &SessionMeta,
) -> Option<&'a dyn Adapter> {
    adapters.iter().map(|a| a.as_ref()).find(|a| a.source() == meta.source)
}

/// Spawn the focused-session tailer. Send `TailCmd::Focus` to switch sessions.
pub fn spawn(adapters: Arc<Vec<Box<dyn Adapter>>>) -> (Sender<TailCmd>, Receiver<TailEvent>) {
    let (cmd_tx, cmd_rx) = channel::<TailCmd>();
    let (ev_tx, ev_rx) = channel::<TailEvent>();

    std::thread::spawn(move || {
        let mut current: Option<(SessionMeta, LineTailer, Highlighter)> = None;
        loop {
            // Drain any pending focus commands (latest wins).
            let mut latest_focus = None;
            while let Ok(cmd) = cmd_rx.try_recv() {
                match cmd {
                    TailCmd::Focus(m) => latest_focus = Some(m),
                }
            }
            if let Some(meta) = latest_focus {
                if ev_tx.send(TailEvent::Cleared).is_err() {
                    break;
                }
                let tailer = LineTailer::new_at_tail(meta.path.clone(), FOCUS_TAIL_BYTES);
                current = Some((meta, tailer, Highlighter::new()));
            }

            if let Some((meta, tailer, hl)) = current.as_mut() {
                if let Some(adapter) = adapter_for(&adapters, meta) {
                    if let Ok(lines) = tailer.poll() {
                        for rec in process_lines(adapter, hl, &meta.id, &lines) {
                            if ev_tx.send(TailEvent::Record(Box::new(rec))).is_err() {
                                return;
                            }
                        }
                    }
                }
            }

            std::thread::sleep(Duration::from_millis(150));
        }
    });

    (cmd_tx, ev_rx)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::event::Annotation;
    use crate::sources::claude::ClaudeAdapter;

    #[test]
    fn processes_lines_and_merges_highlighter_annotations() {
        let adapter = ClaudeAdapter;
        let mut hl = Highlighter::new();
        let sid = "s".to_string();
        let lines = vec![
            r#"{"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"t","is_error":true,"content":"err"}]}}"#.to_string(),
        ];
        let recs = process_lines(&adapter, &mut hl, &sid, &lines);
        assert_eq!(recs.len(), 1);
        // Highlighter adds Error to the failed tool result.
        assert!(recs[0].annotations.contains(&Annotation::Error));
    }
}
