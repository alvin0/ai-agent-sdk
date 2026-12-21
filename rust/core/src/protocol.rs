//! Admission rules for streamed model responses. Hosts retain the stream payloads.

use std::{collections::HashSet, fmt};

pub mod admission_codes;
pub mod assembly;
pub mod block_codes;
pub mod blocks;
pub mod window;

const WINDOW_MAX_EVENTS: f64 = 64.0;
const WINDOW_BYTE_RADIX: f64 = 65_536.0;

/// Chunk properties that affect admission or visibility.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ChunkKind {
    Other,
    BlockDelta,
    BlockEnd,
    Finish,
}

/// A binding supplied a chunk discriminant unknown to the core.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UnknownChunkKind(f64);

impl fmt::Display for UnknownChunkKind {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "unknown stream chunk kind {}", self.0)
    }
}

impl std::error::Error for UnknownChunkKind {}

impl TryFrom<f64> for ChunkKind {
    type Error = UnknownChunkKind;

    fn try_from(value: f64) -> Result<Self, Self::Error> {
        match value {
            0.0 => Ok(Self::Other),
            1.0 => Ok(Self::BlockDelta),
            2.0 => Ok(Self::BlockEnd),
            3.0 => Ok(Self::Finish),
            value => Err(UnknownChunkKind(value)),
        }
    }
}

/// What a host should do with a chunk after serialization and validation.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u32)]
pub enum Admission {
    Publish = admission_codes::PUBLISH,
    Suppress = admission_codes::SUPPRESS,
    EventLimit = admission_codes::EVENT_LIMIT,
    ByteLimit = admission_codes::BYTE_LIMIT,
    AfterFinish = admission_codes::AFTER_FINISH,
}

/// Per-response order, resource and visibility tracking for streamed chunks.
#[derive(Debug)]
pub struct StreamAdmission {
    max_events: f64,
    max_bytes: f64,
    events: f64,
    response_bytes: f64,
    saw_finish: bool,
    closed_blocks: HashSet<u64>,
    closed_without_index: bool,
}

impl StreamAdmission {
    /// Pass positive safe integers for the limits, or infinity for an unlimited counter.
    #[must_use]
    pub fn new(max_events: f64, max_bytes: f64) -> Self {
        Self {
            max_events,
            max_bytes,
            events: 0.0,
            response_bytes: 0.0,
            saw_finish: false,
            closed_blocks: HashSet::new(),
            closed_without_index: false,
        }
    }

    /// Resource checks precede terminal order checks. Deltas after a block's
    /// first close still count toward the limits but remain invisible.
    pub fn accept(&mut self, serialized_bytes: f64, kind: ChunkKind, index: f64) -> Admission {
        let decision = self.check(serialized_bytes);
        if decision == Admission::Publish {
            return self.observe(kind, Some(index));
        }
        decision
    }

    /// Check an incoming chunk before the host inspects its payload for publication.
    pub fn check(&mut self, serialized_bytes: f64) -> Admission {
        self.check_batch(1.0, serialized_bytes)
    }

    /// Settle previously granted chunks and check the next chunk. On success,
    /// return the remaining window as `events * 65536 + bytes`. The host may
    /// publish chunks within both allowances before calling again. Negative
    /// values encode the same rejection as `check`.
    pub fn check_window(&mut self, events: f64, serialized_bytes: f64) -> f64 {
        let decision = self.check_batch(events, serialized_bytes);
        if decision != Admission::Publish {
            return -f64::from(decision as u32);
        }
        let events = (self.max_events - self.events).min(WINDOW_MAX_EVENTS);
        let bytes = (self.max_bytes - self.response_bytes).min(WINDOW_BYTE_RADIX - 1.0);
        events * WINDOW_BYTE_RADIX + bytes
    }

    fn check_batch(&mut self, events: f64, serialized_bytes: f64) -> Admission {
        self.events += events;
        self.response_bytes += serialized_bytes;
        if self.events > self.max_events {
            return Admission::EventLimit;
        }
        if self.response_bytes > self.max_bytes {
            return Admission::ByteLimit;
        }
        if self.saw_finish {
            return Admission::AfterFinish;
        }
        Admission::Publish
    }

    /// Record the observable shape of a chunk the host has already admitted.
    pub fn observe(&mut self, kind: ChunkKind, index: Option<f64>) -> Admission {
        match kind {
            ChunkKind::BlockDelta if self.is_closed(index) => return Admission::Suppress,
            ChunkKind::BlockEnd => self.close(index),
            ChunkKind::Finish => self.saw_finish = true,
            ChunkKind::Other | ChunkKind::BlockDelta => {}
        }
        Admission::Publish
    }

    fn is_closed(&self, index: Option<f64>) -> bool {
        index.map_or(self.closed_without_index, |value| {
            self.closed_blocks.contains(&index_key(value))
        })
    }

    fn close(&mut self, index: Option<f64>) {
        if let Some(index) = index {
            self.closed_blocks.insert(index_key(index));
        } else {
            self.closed_without_index = true;
        }
    }
}

fn index_key(index: f64) -> u64 {
    if index == 0.0 {
        0.0_f64.to_bits()
    } else if index.is_nan() {
        f64::NAN.to_bits()
    } else {
        index.to_bits()
    }
}

#[cfg(test)]
mod tests;
