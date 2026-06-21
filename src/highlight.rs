use crate::event::{Annotation, Event};
use std::collections::VecDeque;

const TOKEN_FLOOR: u64 = 10_000;
const BASELINE_WINDOW: usize = 20;

/// Stateful, rule-based annotator. `Error` is derived per-event; `TokenSpike`
/// needs a rolling baseline of recent turn sizes.
pub struct Highlighter {
    recent_totals: VecDeque<u64>,
}

impl Highlighter {
    pub fn new() -> Self {
        Highlighter { recent_totals: VecDeque::with_capacity(BASELINE_WINDOW) }
    }

    pub fn annotate(&mut self, ev: &Event) -> Vec<Annotation> {
        match ev {
            Event::ToolResult { ok: false, .. } => vec![Annotation::Error],
            Event::Usage { input, output, .. } => {
                let total = input + output;
                let mut out = Vec::new();
                if total >= TOKEN_FLOOR && total as f64 > 2.0 * self.median() {
                    out.push(Annotation::TokenSpike { tokens: total });
                }
                self.record(total);
                out
            }
            _ => vec![],
        }
    }

    fn median(&self) -> f64 {
        if self.recent_totals.is_empty() {
            return 0.0;
        }
        let mut v: Vec<u64> = self.recent_totals.iter().copied().collect();
        v.sort_unstable();
        let mid = v.len() / 2;
        if v.len().is_multiple_of(2) {
            (v[mid - 1] + v[mid]) as f64 / 2.0
        } else {
            v[mid] as f64
        }
    }

    fn record(&mut self, total: u64) {
        if self.recent_totals.len() == BASELINE_WINDOW {
            self.recent_totals.pop_front();
        }
        self.recent_totals.push_back(total);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn usage(input: u64, output: u64) -> Event {
        Event::Usage { input, output, cache_read: 0 }
    }

    #[test]
    fn flags_failed_tool_result_as_error() {
        let mut h = Highlighter::new();
        let ev = Event::ToolResult { id: "x".into(), ok: false, summary: "boom".into(), detail: String::new() };
        assert_eq!(h.annotate(&ev), vec![Annotation::Error]);
    }

    #[test]
    fn ok_tool_result_has_no_annotation() {
        let mut h = Highlighter::new();
        let ev = Event::ToolResult { id: "x".into(), ok: true, summary: "fine".into(), detail: String::new() };
        assert!(h.annotate(&ev).is_empty());
    }

    #[test]
    fn flags_token_spike_above_floor_and_baseline() {
        let mut h = Highlighter::new();
        // Establish a low baseline of small turns.
        for _ in 0..5 {
            assert!(h.annotate(&usage(500, 100)).is_empty());
        }
        // A 50k-token turn is both > floor and > 2x median → spike.
        let ann = h.annotate(&usage(45_000, 5_000));
        assert!(ann.contains(&Annotation::TokenSpike { tokens: 50_000 }));
    }

    #[test]
    fn small_turn_above_baseline_but_below_floor_is_not_spike() {
        let mut h = Highlighter::new();
        for _ in 0..5 {
            h.annotate(&usage(100, 50));
        }
        // 3000 > 2x median but < 10k floor → no spike.
        assert!(h.annotate(&usage(2_900, 100)).is_empty());
    }
}
