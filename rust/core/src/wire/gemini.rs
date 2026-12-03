//! Step routing and replay policy for Gemini Interactions.

use std::collections::BTreeMap;

const TEXT: u32 = 1;
const REASONING: u32 = 2;
const TOOL_CALL: u32 = 3;
const NONE: u32 = 0;
const MISSING: f64 = -1.0;

/// Allocates dense SDK indices in provider arrival order and preserves open
/// routes until the host has emitted their closing events.
#[derive(Debug, Default)]
pub struct GeminiStream {
    open: BTreeMap<(bool, u64), f64>,
    next_index: f64,
    saw_tool_call: bool,
}

impl GeminiStream {
    pub fn next_index(&mut self) -> f64 {
        let current = self.next_index;
        self.next_index += 1.0;
        current
    }

    pub fn observe_tool_call(&mut self) {
        self.saw_tool_call = true;
    }

    #[must_use]
    pub fn finish(&self, status: &str) -> u32 {
        match status {
            "failed" => 1,
            "cancelled" => 2,
            "requires_action" => 3,
            _ if self.saw_tool_call => 3,
            "incomplete" | "budget_exceeded" => 4,
            _ => 0,
        }
    }

    #[must_use]
    pub fn get(&self, key: f64, opaque: bool) -> f64 {
        self.open.get(&(opaque, key_bits(key))).copied().unwrap_or(MISSING)
    }

    pub fn open(&mut self, key: f64, index: f64, opaque: bool) {
        self.open.insert((opaque, key_bits(key)), index);
    }

    pub fn close(&mut self, key: f64, opaque: bool) {
        self.open.remove(&(opaque, key_bits(key)));
    }
}

fn key_bits(key: f64) -> u64 {
    if key == 0.0 {
        0.0_f64.to_bits()
    } else if key.is_nan() {
        f64::NAN.to_bits()
    } else {
        key.to_bits()
    }
}

#[must_use]
pub fn step_kind(kind: &str) -> u32 {
    match kind {
        "model_output" => TEXT,
        "thought" => REASONING,
        "function_call" => TOOL_CALL,
        _ => NONE,
    }
}

#[must_use]
pub fn delta_action(kind: u32, delta: &str) -> u32 {
    match (kind, delta) {
        (TEXT, "text") => 1,
        (TEXT, "text_annotation_delta") => 2,
        (REASONING, "thought_signature") => 3,
        (REASONING, "thought_summary") => 4,
        (TOOL_CALL, "arguments_delta") => 5,
        _ => 0,
    }
}

#[must_use]
pub fn replay_action(assistant: bool, block: &str) -> u32 {
    match block {
        "text" => 1,
        "image" => 2,
        "document" => 3,
        "reasoning" if assistant => 4,
        "tool-call" if assistant => 5,
        "tool-result" if !assistant => 6,
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::{GeminiStream, delta_action, replay_action, step_kind};

    #[test]
    fn routes_numeric_indices_with_javascript_map_key_equivalence() {
        let mut stream = GeminiStream::default();
        assert_eq!(stream.next_index(), 0.0);
        assert_eq!(stream.next_index(), 1.0);
        stream.open(-0.0, 1.0, false);
        stream.open(0.0, 2.0, true);
        stream.open(f64::NAN, 3.0, false);
        assert_eq!(stream.get(0.0, false), 1.0);
        assert_eq!(stream.get(-0.0, true), 2.0);
        assert_eq!(stream.get(-f64::NAN, false), 3.0);
        stream.close(0.0, false);
        assert_eq!(stream.get(-0.0, false), -1.0);
        assert_eq!(stream.get(0.0, true), 2.0);
    }

    #[test]
    fn failure_precedes_tool_completion_and_tool_precedes_budget() {
        let mut stream = GeminiStream::default();
        assert_eq!(stream.finish("budget_exceeded"), 4);
        assert_eq!(stream.finish("requires_action"), 3);
        assert_eq!(stream.finish("unknown"), 0);
        stream.observe_tool_call();
        assert_eq!(stream.finish("incomplete"), 3);
        assert_eq!(stream.finish("failed"), 1);
        assert_eq!(stream.finish("cancelled"), 2);
    }

    #[test]
    fn accepts_only_the_matching_step_delta_and_replay_channel() {
        assert_eq!(delta_action(step_kind("unknown"), "text"), 0);
        assert_eq!(delta_action(step_kind("model_output"), "text_annotation_delta"), 2);
        assert_eq!(delta_action(step_kind("thought"), "text_annotation_delta"), 0);
        assert_eq!(delta_action(step_kind("thought"), "thought_signature"), 3);
        assert_eq!(delta_action(step_kind("thought"), "thought_summary"), 4);
        assert_eq!(delta_action(step_kind("function_call"), "arguments_delta"), 5);
        assert_eq!(replay_action(true, "document"), 3);
        assert_eq!(replay_action(false, "tool-result"), 6);
        assert_eq!(replay_action(true, "tool-result"), 0);
        assert_eq!(replay_action(true, "reasoning"), 4);
    }
}
