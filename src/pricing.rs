pub struct ModelInfo {
    pub context_window: u64,
    pub input_per_mtok: f64,
    pub output_per_mtok: f64,
}

/// Approximate, current as of June 2026. Substring-matched on the model id.
pub fn lookup(model: &str) -> ModelInfo {
    let m = model.to_lowercase();
    let (ctx, inp, out) = if m.contains("opus") {
        (200_000, 15.0, 75.0)
    } else if m.contains("sonnet") {
        (200_000, 3.0, 15.0)
    } else if m.contains("haiku") {
        (200_000, 1.0, 5.0)
    } else if m.contains("gpt") || m.contains("codex") || m.contains("o4") {
        (258_400, 2.5, 10.0)
    } else {
        (200_000, 3.0, 15.0) // sensible default; never zero context
    };
    ModelInfo { context_window: ctx, input_per_mtok: inp, output_per_mtok: out }
}

/// Compact display name: drop a leading `claude-`, turn the last two `-N` groups
/// into `N.N`. Best-effort; returns the trimmed input if no rule applies.
pub fn short_model(model: &str) -> String {
    let s = model.trim();
    let body = s.strip_prefix("claude-").unwrap_or(s);
    // sonnet-4-5 → sonnet-4.5
    let parts: Vec<&str> = body.split('-').collect();
    if parts.len() >= 3 {
        if let (Ok(_), Ok(_)) = (
            parts[parts.len() - 2].parse::<u32>(),
            parts[parts.len() - 1].parse::<u32>(),
        ) {
            let head = parts[..parts.len() - 2].join("-");
            return format!("{head}-{}.{}", parts[parts.len() - 2], parts[parts.len() - 1]);
        }
    }
    body.to_string()
}

pub fn cost(tokens_in: u64, tokens_out: u64, model: &str) -> f64 {
    let info = lookup(model);
    (tokens_in as f64 * info.input_per_mtok + tokens_out as f64 * info.output_per_mtok) / 1_000_000.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn looks_up_by_substring_and_falls_back() {
        assert_eq!(lookup("claude-sonnet-4-5").context_window, 200_000);
        assert_eq!(lookup("claude-opus-4-1").context_window, 200_000);
        assert!(lookup("gpt-5-codex").context_window >= 200_000);
        // unknown → default, non-zero so ctx% never divides by zero
        assert!(lookup("totally-unknown").context_window > 0);
    }

    #[test]
    fn shortens_model_names() {
        assert_eq!(short_model("claude-sonnet-4-5"), "sonnet-4.5");
        assert_eq!(short_model("claude-opus-4-1"), "opus-4.1");
        assert_eq!(short_model("claude-haiku-4-5"), "haiku-4.5");
    }

    #[test]
    fn cost_scales_with_tokens() {
        let c = cost(1_000_000, 0, "claude-sonnet-4-5");
        assert!((c - lookup("claude-sonnet-4-5").input_per_mtok).abs() < 1e-9);
        assert_eq!(cost(0, 0, "anything"), 0.0);
    }
}
