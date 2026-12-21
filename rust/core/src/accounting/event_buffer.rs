//! Queue admission and drain state for public run events.
use std::collections::VecDeque;

pub struct EventBuffer {
    max_events: f64,
    max_bytes: f64,
    bytes: f64,
    stopped: bool,
    closed: bool,
    queue: VecDeque<f64>,
}

impl EventBuffer {
    pub fn new(max_events: f64, max_bytes: f64) -> Self {
        Self {
            max_events,
            max_bytes,
            bytes: 0.0,
            stopped: false,
            closed: false,
            queue: VecDeque::new(),
        }
    }

    /// Check the producer state before invoking JavaScript serialization.
    pub fn push_state(&self) -> u32 {
        if self.stopped { 2 } else { u32::from(self.closed) }
    }

    pub fn enqueue(&mut self, bytes: f64) -> bool {
        let count = u32::try_from(self.queue.len()).map_or(f64::INFINITY, f64::from);
        if count >= self.max_events || self.bytes + bytes > self.max_bytes {
            return false;
        }
        self.queue.push_back(bytes);
        self.bytes += bytes;
        true
    }

    /// Admit the UTF-8 bytes of a host-serialized event in the same binding call.
    pub fn enqueue_json(&mut self, serialized: &str) -> bool {
        let bytes = u32::try_from(serialized.len()).map_or(f64::INFINITY, f64::from);
        self.enqueue(bytes)
    }

    /// Return 0 for pending, 1 for a queued value, or 2 for a drained closed buffer.
    pub fn take(&mut self) -> u32 {
        if let Some(bytes) = self.queue.pop_front() {
            self.bytes -= bytes;
            1
        } else if self.closed {
            2
        } else {
            0
        }
    }

    pub fn close(&mut self, discard: bool) {
        self.closed = true;
        if discard {
            self.stopped = true;
            self.queue.clear();
            self.bytes = 0.0;
        }
    }
}
