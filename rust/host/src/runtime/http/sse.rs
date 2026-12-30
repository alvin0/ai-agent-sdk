//! Demand-driven standalone SSE. Reads may come from any asynchronous transport.
use super::{Error, SseEvent, SseLimits};
use crate::core::http::SseDecoder;
use std::collections::VecDeque;

/// Decode arbitrary network reads. The reader owns its source and drops it on error,
/// EOF or cancellation. No network read starts until the prior batch is exhausted.
pub struct SseReader<R, A = fn() -> Result<(), Error>> {
    source: Option<R>,
    activity: A,
    limits: SseLimits,
    decoder: Option<SseDecoder>,
    events: VecDeque<SseEvent>,
}

impl<R: AsyncFnMut() -> Result<Option<Vec<u8>>, Error>> SseReader<R> {
    /// Read up to 100,000 events and 1,048,576 UTF-16 units per event by default.
    /// The source controls transport timeouts and response byte limits.
    pub fn new(read: R) -> Self {
        Self {
            source: Some(read),
            activity: || Ok(()),
            limits: SseLimits::default(),
            decoder: None,
            events: VecDeque::new(),
        }
    }
}

impl<R, A> SseReader<R, A> {
    /// Set the total event and per-event character limits before the first read.
    pub fn limits(mut self, max_events: usize, max_event_chars: usize) -> Self {
        self.limits.max_events = max_events;
        self.limits.max_event_chars = max_event_chars;
        self
    }

    /// Observe each non-empty read and each comment. By default no observer is installed.
    pub fn on_activity<B: FnMut() -> Result<(), Error>>(self, activity: B) -> SseReader<R, B> {
        SseReader {
            source: self.source,
            activity,
            limits: self.limits,
            decoder: self.decoder,
            events: self.events,
        }
    }
}

impl<R: AsyncFnMut() -> Result<Option<Vec<u8>>, Error>, A: FnMut() -> Result<(), Error>> SseReader<R, A> {
    /// Pull the next event. Failure terminates this stream, preserving the primary error.
    pub async fn next_event(&mut self) -> Result<Option<SseEvent>, Error> {
        let result = self.pull().await;
        if result.is_err() {
            self.source = None;
            self.decoder = None;
        }
        result
    }

    async fn pull(&mut self) -> Result<Option<SseEvent>, Error> {
        while self.events.is_empty() {
            let Some(read) = &mut self.source else { return Ok(None) };
            let bytes = read().await?;
            if bytes.is_none() {
                self.source = None;
            }
            if bytes.as_ref().is_some_and(|chunk| !chunk.is_empty()) {
                (self.activity)()?;
            }
            let decoder = self.decoder.get_or_insert_with(|| SseDecoder::new(&self.limits));
            let mut comments = 0;
            let events = decoder.observed_events(bytes.as_deref(), &mut comments);
            for _ in 0..comments {
                (self.activity)()?;
            }
            self.events = events.map_err(fault)?;
        }
        Ok(self.events.pop_front())
    }
}

fn fault(error: crate::core::http::SseError) -> Error {
    Error::model(error.code, error.message)
}
