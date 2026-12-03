//! Portable policies for OpenAI-compatible Chat Completions.

use core::cmp::Ordering;

pub mod think;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[repr(u8)]
pub enum ChatFinish {
    #[default]
    Pending = 0,
    Other = 1,
    Length = 2,
    ToolCalls = 3,
    ContentFilter = 4,
    Stop = 5,
}

#[derive(Default)]
pub struct ChatStreamPolicy {
    choice: Option<f64>,
    next_index: f64,
    finish: ChatFinish,
}

impl ChatStreamPolicy {
    pub fn follow_choice(&mut self, index: f64) -> bool {
        let choice = self.choice.get_or_insert(index);
        *choice == index && self.finish == ChatFinish::Pending
    }

    pub fn next_block(&mut self) -> f64 {
        let index = self.next_index;
        self.next_index += 1.0;
        index
    }

    pub fn finish(&mut self, reason: &str) {
        self.finish = match reason {
            "stop" => ChatFinish::Stop,
            "length" => ChatFinish::Length,
            "tool_calls" | "function_call" => ChatFinish::ToolCalls,
            "content_filter" => ChatFinish::ContentFilter,
            _ => ChatFinish::Other,
        };
    }

    #[must_use]
    pub fn finish_kind(&self) -> ChatFinish {
        self.finish
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[repr(u8)]
pub enum MessageFlush {
    #[default]
    Continue = 0,
    Assistant = 1,
    UserText = 2,
    UserParts = 3,
    Discard = 4,
}

#[derive(Default)]
struct Group {
    text: bool,
    image: bool,
    calls: bool,
}

impl Group {
    fn flush(&mut self, assistant: bool) -> MessageFlush {
        let Self { text, image, calls } = core::mem::take(self);
        match (assistant, text, image, calls) {
            (_, false, false, false) => MessageFlush::Continue,
            (true, _, _, _) => MessageFlush::Assistant,
            (false, _, true, _) => MessageFlush::UserParts,
            (false, true, false, _) => MessageFlush::UserText,
            (false, false, false, true) => MessageFlush::Discard,
        }
    }
}

/// One action per input block followed by a final flush.
/// Input kinds denote ignored content, text, image, call, and result (0–4).
#[must_use]
pub fn message_plan(kinds: &[u8], assistant: bool) -> Vec<u8> {
    let mut group = Group::default();
    let mut actions = Vec::with_capacity(kinds.len().saturating_add(1));
    for &kind in kinds {
        let mut action = MessageFlush::Continue;
        match kind {
            1 => group.text = true,
            2 => group.image = true,
            3 => group.calls = true,
            4 => action = group.flush(assistant),
            _ => {}
        }
        actions.push(action as u8);
    }
    actions.push(group.flush(assistant) as u8);
    actions
}

/// Stable wire-index order. Indexes come from JSON numbers, which can overflow
/// to infinities. Callers with a NaN index use their JavaScript comparator.
#[must_use]
pub fn tool_order(indexes: &[f64]) -> Vec<u32> {
    if indexes.iter().any(|index| index.is_nan()) {
        return Vec::new();
    }
    let mut entries: Vec<_> = indexes.iter().copied().enumerate().collect();
    entries.sort_by(|(_, left), (_, right)| left.partial_cmp(right).unwrap_or(Ordering::Equal));
    entries
        .into_iter()
        .filter_map(|(position, _)| u32::try_from(position).ok())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{ChatFinish, ChatStreamPolicy, message_plan, tool_order};

    #[test]
    fn follows_first_choice_and_preserves_terminal_signal() {
        let mut stream = ChatStreamPolicy::default();
        assert!(stream.follow_choice(4.0));
        assert!(!stream.follow_choice(0.0));
        assert_eq!(stream.next_block(), 0.0);
        assert_eq!(stream.next_block(), 1.0);
        stream.finish("function_call");
        assert_eq!(stream.finish_kind(), ChatFinish::ToolCalls);
        assert!(!stream.follow_choice(4.0));
    }

    #[test]
    fn separates_tool_results_and_distinguishes_empty_groups_from_discarded_calls() {
        let kinds = [0, 4, 1, 3, 4, 3, 4, 2];
        assert_eq!(message_plan(&kinds, true), [0, 0, 0, 0, 1, 0, 1, 0, 1]);
        assert_eq!(message_plan(&kinds, false), [0, 0, 0, 0, 2, 0, 4, 0, 3]);
    }

    #[test]
    fn keeps_stable_order_for_equal_wire_indexes_and_sorts_infinities() {
        assert_eq!(
            tool_order(&[f64::INFINITY, 0.0, -0.0, f64::NEG_INFINITY, 2.0]),
            [3, 1, 2, 4, 0]
        );
        assert!(tool_order(&[f64::NAN]).is_empty());
    }
}
