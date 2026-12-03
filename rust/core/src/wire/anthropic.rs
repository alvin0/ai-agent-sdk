//! The portable state of one Anthropic Messages stream and request.
//!
//! Hosts keep opaque wire objects and assign stable slots to their indexes and
//! native tool call IDs. A duplicate stream index retains its original slot.

use std::{error::Error, fmt};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct InvalidAnthropicSlot(pub u32);

impl fmt::Display for InvalidAnthropicSlot {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "Anthropic stream slot {} is not contiguous", self.0)
    }
}

impl Error for InvalidAnthropicSlot {}

#[derive(Debug)]
struct Block {
    native_key: Option<u32>,
    closed: bool,
}

#[derive(Debug)]
pub struct AnthropicStream {
    slots: Vec<Block>,
    json_output: bool,
    saw_answer: bool,
}

impl AnthropicStream {
    pub fn new(json_output: bool) -> Self {
        Self {
            slots: Vec::new(),
            json_output,
            saw_answer: false,
        }
    }

    pub fn opened(&mut self, slot: u32, native_key: Option<u32>) -> Result<(), InvalidAnthropicSlot> {
        let index = usize::try_from(slot).map_err(|_| InvalidAnthropicSlot(slot))?;
        let block = Block {
            native_key,
            closed: false,
        };
        if let Some(previous) = self.slots.get_mut(index) {
            *previous = block;
        } else if index == self.slots.len() {
            self.slots.push(block);
        } else {
            return Err(InvalidAnthropicSlot(slot));
        }
        Ok(())
    }

    pub fn native_owner(&self, key: u32) -> Option<u32> {
        let index = self.slots.iter().position(|block| block.native_key == Some(key))?;
        u32::try_from(index).ok()
    }

    pub fn next_native(&self, start: u32) -> Option<u32> {
        let start = usize::try_from(start).ok()?;
        let (index, _) = self
            .slots
            .iter()
            .enumerate()
            .skip(start)
            .find(|(_, block)| block.native_key.is_some() && !block.closed)?;
        u32::try_from(index).ok()
    }

    pub fn close(&mut self, slot: u32, is_answer: bool) -> bool {
        let Some(index) = usize::try_from(slot).ok() else {
            return false;
        };
        let Some(block) = self.slots.get_mut(index) else {
            return false;
        };
        if block.closed {
            return false;
        }
        block.closed = true;
        self.saw_answer |= is_answer;
        true
    }

    pub fn can_recover_json(&self, end_turn: bool) -> bool {
        self.json_output && !self.saw_answer && end_turn
    }

    /// Host stop codes 0–3 carry ordinary, tool-call, length, and refusal
    /// outcomes. Code 4 reports an empty response.
    pub fn finish(&self, stop: u8) -> u8 {
        if self.slots.is_empty() { 4 } else { stop }
    }
}

/// Adjacent Anthropic user or assistant messages form one wire message.
#[derive(Debug, Default)]
pub struct AnthropicRequest {
    role: Option<u8>,
    groups: u32,
}

impl AnthropicRequest {
    pub fn accept(&mut self, role: u8) -> bool {
        if self.role == Some(role) {
            return false;
        }
        self.role = Some(role);
        self.groups = self.groups.saturating_add(1);
        true
    }

    pub fn cache_group(&self) -> Option<u32> {
        self.groups.checked_sub(2)
    }
}

/// Preserve JS floor/min semantics for the legacy budget model. Zero means
/// disabled. NaN remains distinguishable for callers with manually supplied
/// configuration, as it is in the existing serializer.
pub fn anthropic_thinking_budget(requested: f64, max_tokens: f64) -> f64 {
    if requested <= 0.0 {
        return 0.0;
    }
    let allowance = (max_tokens * 0.75).floor();
    if allowance.is_nan() || requested.is_nan() {
        return f64::NAN;
    }
    let capped = allowance.min(requested);
    if capped < 1024.0 { 0.0 } else { capped }
}

#[cfg(test)]
mod tests {
    use super::{AnthropicRequest, AnthropicStream, InvalidAnthropicSlot, anthropic_thinking_budget};

    #[test]
    fn replaces_slots_without_reordering_native_correlation() -> Result<(), InvalidAnthropicSlot> {
        let mut stream = AnthropicStream::new(false);
        stream.opened(0, Some(9))?;
        stream.opened(1, Some(9))?;
        assert_eq!(stream.native_owner(9), Some(0));
        assert!(stream.close(0, false));
        assert!(!stream.close(0, false));
        assert_eq!(stream.native_owner(9), Some(0));
        assert_eq!(stream.next_native(0), Some(1));
        stream.opened(0, Some(11))?;
        assert_eq!(stream.next_native(0), Some(0));
        assert_eq!(stream.native_owner(9), Some(1));
        assert_eq!(stream.opened(3, None), Err(InvalidAnthropicSlot(3)));
        Ok(())
    }

    #[test]
    fn structured_recovery_observes_delivered_answer_and_empty_finish() -> Result<(), InvalidAnthropicSlot> {
        let mut stream = AnthropicStream::new(true);
        assert_eq!(stream.finish(0), 4);
        stream.opened(0, None)?;
        assert!(stream.close(0, false));
        assert!(stream.can_recover_json(true));
        assert!(!stream.can_recover_json(false));
        stream.opened(1, None)?;
        assert!(stream.close(1, true));
        assert!(!stream.can_recover_json(true));
        assert_eq!(stream.finish(3), 3);
        Ok(())
    }

    #[test]
    fn retains_latest_role_and_penultimate_cache_group() {
        let mut request = AnthropicRequest::default();
        assert_eq!(request.cache_group(), None);
        assert!(request.accept(1));
        assert!(!request.accept(1));
        assert_eq!(request.cache_group(), None);
        assert!(request.accept(2));
        assert!(!request.accept(2));
        assert_eq!(request.cache_group(), Some(0));
        assert!(request.accept(1));
        assert_eq!(request.cache_group(), Some(1));
    }

    #[test]
    fn thinking_reserves_visible_answer_and_respects_floor() {
        assert_eq!(anthropic_thinking_budget(4096.0, 2000.0), 1500.0);
        assert_eq!(anthropic_thinking_budget(1023.999, 2000.0), 0.0);
        assert_eq!(anthropic_thinking_budget(4096.0, 1366.0), 1024.0);
        assert_eq!(anthropic_thinking_budget(4096.0, 1365.0), 0.0);
        assert!(anthropic_thinking_budget(f64::NAN, 2000.0).is_nan());
    }
}
