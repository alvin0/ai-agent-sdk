//! The stream keeps encoded public events in Rust until the user asks for a batch.
use self::PushFault::Encode;
use super::terminal_packet::Body;
use super::{Fault, wire::WireFault};
use serde::Serialize;
use std::{
    borrow::Cow,
    sync::{Arc, Mutex},
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum QueueFault {
    EventLimit,
    ByteLimit,
}

pub(super) enum PushFault {
    Bound(QueueFault),
    Encode(WireFault),
}

#[derive(Default)]
pub(super) struct Delivery {
    pub(super) typed: Vec<super::agent::Event>,
    pub(super) ready: bool,
    pub(super) batch: Option<EncodedEvents>,
    pub(super) body: Option<Box<Body>>,
    pub(super) admission: Option<Box<Admission>>,
}

impl Delivery {
    pub(super) fn then(mut self, next: Self) -> Self {
        self.typed.extend(next.typed);
        Self {
            typed: self.typed,
            ready: self.ready || next.ready,
            body: next.body.or(self.body),
            admission: next.admission.or(self.admission),
            batch: EncodedEvents::join(self.batch, next.batch),
        }
    }
}

pub(super) struct EncodedEvents(String);

impl EncodedEvents {
    // Complete JSON arrays only. Joining replaces two brackets with one
    // separator, so the payload width (excluding delimiters) is additive.
    fn join(first: Option<Self>, next: Option<Self>) -> Option<Self> {
        match (first, next) {
            (Some(mut first), Some(next)) => {
                first.append(&next.0);
                Some(first)
            }
            (first, next) => first.or(next),
        }
    }

    fn append(&mut self, next: &str) {
        self.0.pop();
        self.0.push(',');
        self.0.push_str(next.strip_prefix('[').unwrap_or(next));
    }

    pub(super) fn as_json(&self) -> &str {
        &self.0
    }
}

#[derive(Clone, Copy)]
pub(super) enum BatchMode {
    Buffered,
    Inline,
}

pub(super) enum Take {
    Batch(String),
    Pending,
    Closed,
}

pub(super) struct EventQueue {
    // Buffered spans accumulate directly into the next publication. An
    // attached reader also needs its previous, unacknowledged bytes for
    // admission, but those must never be published a second time.
    current: Option<EncodedEvents>,
    unacknowledged: Option<EncodedEvents>,
    // Buffered child spans share one writer until the publication drains.
    scratch: Vec<u8>,
    limit: Limits,
    charges: std::collections::VecDeque<(usize, usize)>,
    stored_count: usize,
    stored_bytes: usize,
    exact_bytes: Option<usize>,
    closed: bool,
    waiting: bool,
    attached: bool,
}

pub(super) struct Limits {
    pub(super) max_events: usize,
    pub(super) max_bytes: usize,
}

impl EventQueue {
    pub(super) fn new(limit: Limits) -> Self {
        Self {
            current: None,
            unacknowledged: None,
            scratch: Vec::new(),
            limit,
            charges: Default::default(),
            stored_count: 0,
            stored_bytes: 0,
            exact_bytes: None,
            closed: false,
            waiting: false,
            attached: false,
        }
    }

    pub(super) fn enqueue(&mut self, events: &[impl Serialize]) -> Result<(), PushFault> {
        self.stage(events, false)
    }

    fn stage(&mut self, events: &[impl Serialize], defer: bool) -> Result<(), PushFault> {
        if self.closed || events.is_empty() {
            return Ok(());
        }
        let count = self.stored_count.saturating_add(events.len());
        if count > self.limit.max_events {
            return Err(PushFault::Bound(QueueFault::EventLimit));
        }
        // One owned string per output batch. Stage subsequent fragments
        // in reusable storage so a rejected write leaves the batch intact.
        let mut scratch = std::mem::take(&mut self.scratch);
        let output = |error| Encode(WireFault::Output(error));
        let encoded = if !self.attached && self.current.is_some() {
            scratch.clear();
            serde_json::to_writer(&mut scratch, events).map_err(output)?;
            Cow::Borrowed(std::str::from_utf8(&scratch).map_err(|_| Encode(WireFault::Run(Fault::HostFailure)))?)
        } else {
            Cow::Owned(serde_json::to_string(events).map_err(output)?)
        };
        // Ordinary streamed batches drain well below the cap. The longest
        // ECMAScript number spelling fits in 32 bytes. Defer exact accounting
        // until the raw packet cannot prove admission, then stay exact to
        // avoid rescanning the backlog on every enqueue.
        let bytes = self.stored_bytes.saturating_add(encoded.len());
        if self.exact_bytes.is_some()
            || (self.attached && bytes > 64 * 1024)
            || bytes > self.limit.max_bytes / 32
            || encoded.contains(crate::js_json_utf16::MARKER)
        {
            if defer {
                return Err(PushFault::Bound(QueueFault::ByteLimit));
            }
            let prior = self.exact_bytes.unwrap_or_else(|| {
                self.current
                    .iter()
                    .chain(&self.unacknowledged)
                    .map(|batch| packet_bytes(batch.as_json()))
                    .fold(0usize, usize::saturating_add)
                    .saturating_sub(self.stored_count)
            });
            let total = prior.saturating_add(packet_bytes(&encoded).saturating_sub(events.len()));
            if total > self.limit.max_bytes {
                return Err(PushFault::Bound(QueueFault::ByteLimit));
            }
            self.exact_bytes = Some(total);
        }
        match encoded {
            Cow::Borrowed(fragment) => {
                self.current
                    .as_mut()
                    .ok_or(Encode(WireFault::Run(Fault::HostFailure)))?
                    .append(fragment);
            }
            Cow::Owned(batch) => {
                self.unacknowledged = EncodedEvents::join(self.unacknowledged.take(), self.current.take());
                self.current = Some(EncodedEvents(batch));
            }
        }
        if scratch.capacity() <= 64 * 1024 {
            self.scratch = scratch;
        }
        self.stored_count = count;
        self.stored_bytes = bytes;
        Ok(())
    }

    // Retain at most 64 KiB until the next acknowledgement so a later
    // near-limit batch can recover exact JS widths. Never replay the prefix.
    fn transfer(&mut self, closing: bool) -> Option<EncodedEvents> {
        if self.exact_bytes.is_none() && !closing {
            return self.current.as_ref().map(|batch| EncodedEvents(batch.0.clone()));
        }
        self.unacknowledged = None;
        self.current.take()
    }

    pub(super) fn take(&mut self) -> Take {
        if let Some(EncodedEvents(result)) = EncodedEvents::join(self.unacknowledged.take(), self.current.take()) {
            self.waiting = false;
            self.charges.clear();
            self.stored_count = 0;
            self.stored_bytes = 0;
            self.exact_bytes = None;
            Take::Batch(result)
        } else if self.closed {
            Take::Closed
        } else {
            self.waiting = true;
            Take::Pending
        }
    }

    pub(super) fn close(&mut self, discard: bool) {
        self.closed = true;
        self.waiting = false;
        if discard {
            self.current = None;
            self.unacknowledged = None;
            self.charges.clear();
            self.stored_count = 0;
            self.stored_bytes = 0;
            self.exact_bytes = None;
        }
    }
}

// Exclude the fixed array overhead here and the per-event separators at admission.
fn packet_bytes(encoded: &str) -> usize {
    let payload = if encoded.contains(crate::js_json_utf16::MARKER) {
        Cow::Owned(crate::js_json_utf16::decode_with(encoded.to_owned(), true))
    } else {
        Cow::Borrowed(encoded)
    };
    super::wire::encoded_bytes(&payload).saturating_sub(1)
}

fn push_error(cause: PushFault) -> WireFault {
    match cause {
        Encode(error) => error,
        PushFault::Bound(QueueFault::EventLimit | QueueFault::ByteLimit) => WireFault::Run(Fault::EventBufferOverflow),
    }
}

/// Minimum cumulative reader progress required to admit each event. The
/// host observes actual iterator pulls, including consumers that never read.
#[derive(Serialize)]
pub(super) struct Admission {
    prior: usize,
    reads: Vec<usize>,
    pub(super) report: Option<serde_json::Value>,
}

mod frames;
/// A consumer's independent lease on one run's buffered public delivery.
#[derive(Clone)]
pub struct RunEvents(Arc<Mutex<EventQueue>>);

impl RunEvents {
    pub(super) fn typed() -> Self {
        Self(Arc::new(Mutex::new(EventQueue::new(Limits {
            max_events: 0,
            max_bytes: 0,
        }))))
    }
    pub fn new(max_events: f64, max_bytes: f64) -> Result<Self, Fault> {
        let limit = |value: f64| {
            #[expect(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "Checked positive safe integer"
            )]
            let to_integer = |integer: f64| integer as u64;
            if value >= 1.0 && crate::accounting::is_safe_integer(value) {
                Ok(usize::try_from(to_integer(value)).unwrap_or(usize::MAX))
            } else {
                Err(Fault::InvalidConfig)
            }
        };
        let max_events = limit(max_events)?;
        let max_bytes = limit(max_bytes)?;
        Ok(Self(Arc::new(Mutex::new(EventQueue::new(Limits {
            max_events,
            max_bytes,
        })))))
    }

    /// Attached consumers acknowledge batches on their next pull.
    pub(super) fn attached(max_events: f64, max_bytes: f64) -> Result<Self, Fault> {
        let result = Self::new(max_events, max_bytes)?;
        result.0.lock().map_err(|_| Fault::HostFailure)?.attached = true;
        Ok(result)
    }

    pub(super) fn publish(
        &self,
        events: &[impl Serialize],
        closing: bool,
        mode: BatchMode,
    ) -> Result<Delivery, WireFault> {
        self.publish_batch(events, (closing, mode), None)
    }

    pub(super) fn publish_batch(
        &self,
        events: &[impl Serialize],
        (closing, mode): (bool, BatchMode),
        answer: Option<&str>,
    ) -> Result<Delivery, WireFault> {
        if events.is_empty() && !closing {
            return Ok(Delivery::default());
        }
        let mut queue = self.0.lock().map_err(|_| WireFault::Run(Fault::HostFailure))?;
        if queue.attached
            && let Some(text) = answer
        {
            let body = (text.len() >= super::text::LARGE)
                .then(|| Body::new(text).map(Box::new))
                .transpose()?;
            if body.is_some() || queue.exact_bytes.is_some() {
                return queue.attached_frames(events, closing, body);
            }
            match queue.stage(events, true) {
                Ok(()) => {}
                Err(Encode(error)) => return Err(error),
                Err(PushFault::Bound(_)) => return queue.attached_frames(events, closing, None),
            }
        } else {
            queue.enqueue(events).map_err(push_error)?;
        }
        let mut delivery = Delivery {
            ready: !events.is_empty() || closing,
            ..Delivery::default()
        };
        if queue.attached {
            if !events.is_empty() {
                delivery.batch = queue.transfer(closing);
            }
        } else if (queue.waiting || matches!(mode, BatchMode::Inline))
            && let Take::Batch(encoded) = queue.take()
        {
            delivery.batch = Some(EncodedEvents(encoded));
        }
        if closing {
            queue.close(false);
        }
        Ok(delivery)
    }

    pub(super) fn append(&self, events: &[impl Serialize]) -> Result<(), WireFault> {
        self.0
            .lock()
            .map_err(|_| WireFault::Run(Fault::HostFailure))?
            .enqueue(events)
            .map_err(push_error)
    }

    /// Empty means pending and null means the stream was closed and drained.
    /// A batch is already encoded and crosses the carrier as-is.
    /// The previous publication was consumed and the next read is pending.
    /// Never drain unsolicited batches here: account for them until publication.
    pub(super) fn request_batch(&self) -> Result<(), WireFault> {
        let mut queue = self.0.lock().map_err(|_| WireFault::Run(Fault::HostFailure))?;
        if !queue.closed {
            if queue.attached {
                queue.current = None;
                queue.unacknowledged = None;
                queue.charges.clear();
                queue.stored_count = 0;
                queue.stored_bytes = 0;
                queue.exact_bytes = None;
            } else {
                queue.waiting = true;
            }
        }
        Ok(())
    }

    pub fn take(&self) -> Result<String, Fault> {
        let mut queue = self.0.lock().map_err(|_| Fault::HostFailure)?;
        Ok(match queue.take() {
            Take::Batch(encoded) => crate::js_json_utf16::decode_with(encoded, true),
            Take::Pending => String::new(),
            Take::Closed => "null".into(),
        })
    }

    pub fn close(&self, discard: bool) -> Result<(), Fault> {
        let mut queue = self.0.lock().map_err(|_| Fault::HostFailure)?;
        queue.close(discard);
        Ok(())
    }
}

#[cfg(test)]
mod tests;
