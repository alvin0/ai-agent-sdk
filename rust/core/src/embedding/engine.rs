//! A synchronous embedding call. Hosts own vectors, clocks and all I/O.

mod error;
mod model;
mod planning;
mod report;
mod retry;
mod settlement;
#[cfg(test)]
mod tests;
mod validation;

pub use error::{Cancellation, EmbeddingError, Issue, ProviderError};
pub use model::{Limits, Profile, Purpose, Settings, Truncation};
pub use report::{Advisory, Counters, Coverage, Notice, Outcome, Source, Usage, Warning, storage_vector};
pub use retry::{Recovery, RetryPolicy};
pub use validation::{VectorFacts, indexes, vectors};

use super::{default_token_estimate, request};
use planning::Plans;
use report::Report;
use std::collections::BTreeMap;

/// Text facts for admission and optional key derivation.
#[derive(Clone, Debug)]
pub struct Input {
    /// UTF-8 length of the joined text.
    pub bytes: u32,
    /// Only needed when caching is enabled.
    pub parts: Vec<String>,
}

impl Input {
    /// Measure one text. Retain its content only when computing a cache key.
    pub fn text(text: &str, cache: bool) -> Result<Self, EmbeddingError> {
        let bytes = u32::try_from(text.len()).map_err(|_| EmbeddingError::Configuration("input too large".into()))?;
        let parts = if cache { vec![text.to_owned()] } else { Vec::new() };
        Ok(Self { bytes, parts })
    }
}

/// Input to the application-independent scheduler.
pub struct Request {
    /// Captured model and limits.
    pub settings: Settings,
    /// Absent for an unrecognized purpose at a foreign interface.
    pub purpose: Option<Purpose>,
    /// Captured generation's space, if already derived.
    pub space: Option<String>,
    /// Whether token estimates must come from a host callback.
    pub custom_estimator: bool,
}

/// Evidence from one cache read.
#[derive(Debug)]
pub struct CacheFacts {
    /// Declared entry space.
    pub space: String,
    /// Measurements of the detached vector.
    pub vector: VectorFacts,
}

/// A physical send and the size facts for observing it.
#[derive(Debug, Clone)]
pub struct Batch {
    /// Zero-based plan ordinal.
    pub id: u32,
    /// Original input indexes in request order.
    pub indexes: Vec<u32>,
    /// One-based attempt number.
    pub attempt: u32,
    /// Sum of the text lengths.
    pub bytes: f64,
    /// Sum of the estimates.
    pub estimated_tokens: f64,
}

/// Measurements requested from a custom estimator.
#[derive(Debug)]
pub struct Measure {
    /// Pending input indexes, in order.
    pub indexes: Vec<u32>,
    /// Remaining items, tokens and bytes before one lookahead.
    pub credit: [f64; 3],
    /// Is the batch empty before these measurements?
    pub empty: bool,
}

/// Instructions issued by the core. Only Send, Wait and Write may overlap across tickets.
#[derive(Debug)]
pub enum Effect {
    /// Measure all inputs against the declared per-item limit.
    CheckLengths,
    /// Read these keys sequentially.
    Read(Vec<String>),
    /// Measure a prefix of pending inputs, stopping at the first boundary.
    Measure(Measure),
    /// Send one attempt.
    Send(Batch),
    /// Supply a jitter draw for this batch.
    Draw(u32),
    /// Wait before sending the next attempt.
    Wait {
        /// Batch ordinal.
        batch: u32,
        /// Delay in milliseconds.
        delay_ms: f64,
        /// Attempt that failed.
        attempt: u32,
    },
    /// Store a validated batch in response order using the corresponding read keys.
    Write(u32),
    /// End observation for one ticket and poll again.
    End(u32, Option<EmbeddingError>),
    /// Wait for an outstanding receipt.
    Pending,
    /// Read usage in dispatch order once all batches have settled.
    Collect,
    /// Publish the result.
    Finish(Outcome),
}

/// Typed responses to effects. A poll asks for additional available work.
#[derive(Debug)]
pub enum Receipt {
    /// The host cancelled and discarded all outstanding work.
    Cancelled,
    /// Request work, with the latest cancellation fact.
    Poll { cancelled: bool },
    /// Per-item estimates for the entire call.
    Lengths(Vec<f64>),
    /// Ordered cache reads. Faults are represented by missing entries.
    Read(Vec<Option<CacheFacts>>),
    /// Estimates measured for a planning credit.
    Measured(Vec<f64>),
    /// A provider response in its original order.
    Sent(u32, Vec<VectorFacts>),
    /// One physical send failed.
    Failed {
        /// Batch ordinal.
        batch: u32,
        /// Provider rejection.
        failure: ProviderError,
        /// Cancellation observed after the failure.
        cancelled: bool,
    },
    /// Jitter draw in the unit interval.
    Drawn(u32, f64),
    /// Actual elapsed time and cancellation observed by the timer.
    Waited {
        /// Batch ordinal.
        batch: u32,
        /// Actual wait in milliseconds.
        elapsed_ms: f64,
        /// Whether the wait was interrupted.
        cancelled: bool,
    },
    /// All cache writes attempted for this batch.
    Written(u32),
    /// A host callback outside provider retry failed.
    Fault(Option<u32>, EmbeddingError),
    /// One counter pair per successful batch.
    Usage(Vec<Option<Counters>>),
}

#[derive(PartialEq)]
enum Phase {
    Start,
    Lengths,
    Reads,
    Running,
    Measuring,
    Collect,
    Done,
}

#[derive(PartialEq)]
enum Ticket {
    Sending,
    Drawing,
    Waiting,
    Writing,
}

/// The state of one admitted call. No ambient runtime, random source or signal.
pub struct Call {
    settings: Settings,
    purpose: Purpose,
    space: String,
    inputs: Vec<Input>,
    phase: Phase,
    plans: Plans,
    tickets: BTreeMap<u32, Ticket>,
    report: Report,
    failure: Option<EmbeddingError>,
    cancelled: bool,
    exhausted: bool,
    cache_hits: u32,
    attempts: u32,
    waited_ms: f64,
}

impl Call {
    /// Admit a prepared generation before reading from a cache or provider.
    pub fn new(request: Request, inputs: Vec<Input>) -> Result<Self, EmbeddingError> {
        let Request {
            settings,
            purpose,
            space,
            custom_estimator,
        } = request;
        settings.validate()?;
        let space = space.unwrap_or_else(|| settings.profile.space());
        let purpose = validation::validate(&settings, purpose, &inputs, &space)?;
        let plans = Plans::new(settings.limits.planner(settings.catalog)?, custom_estimator);
        let report = Report {
            sources: vec![None; inputs.len()],
            ..Report::default()
        };
        Ok(Self {
            settings,
            space,
            inputs,
            purpose,
            phase: Phase::Start,
            plans,
            tickets: BTreeMap::new(),
            report,
            failure: None,
            cancelled: false,
            exhausted: false,
            cache_hits: 0,
            attempts: 0,
            waited_ms: 0.0,
        })
    }

    /// Cache hits after partition.
    pub fn cache_hits(&self) -> u32 {
        self.cache_hits
    }

    /// Attempts of terminal batches for the observation channel.
    pub fn attempts(&self) -> u32 {
        self.attempts
    }

    /// Cumulative observed retry wait across tickets.
    pub fn waited_ms(&self) -> f64 {
        self.waited_ms
    }

    /// Apply one host receipt. The first failure wins after all admitted siblings settle.
    pub fn resume(&mut self, receipt: Receipt) -> Result<Effect, EmbeddingError> {
        match receipt {
            Receipt::Cancelled => {
                self.tickets.clear();
                self.phase = Phase::Done;
                Err(EmbeddingError::Cancelled(Cancellation::Call))
            }
            Receipt::Poll { cancelled } => self.poll(cancelled),
            Receipt::Lengths(rows) if self.phase == Phase::Lengths => self.checked(rows),
            Receipt::Read(rows) if self.phase == Phase::Reads => self.partition(rows),
            Receipt::Measured(rows) if self.phase == Phase::Measuring => self.measured(rows),
            Receipt::Sent(id, vectors) => self.accept(id, vectors),
            Receipt::Failed {
                batch,
                failure,
                cancelled,
            } => self.recover(batch, failure, cancelled),
            Receipt::Drawn(id, draw) => self.drawn(id, draw),
            Receipt::Waited {
                batch,
                elapsed_ms,
                cancelled,
            } => self.waited(batch, elapsed_ms, cancelled),
            Receipt::Written(id) => {
                self.require(id, Ticket::Writing)?;
                self.end(id, None)
            }
            Receipt::Fault(Some(id), error) => self.end(id, Some(error)),
            Receipt::Fault(None, error) => {
                self.failure.get_or_insert(error);
                self.phase = Phase::Running;
                self.poll(false)
            }
            Receipt::Usage(rows) if self.phase == Phase::Collect => {
                self.phase = Phase::Done;
                self.report
                    .finish(rows, std::mem::take(&mut self.space))
                    .map(Effect::Finish)
            }
            _ => Err(EmbeddingError::protocol()),
        }
    }

    fn poll(&mut self, cancelled: bool) -> Result<Effect, EmbeddingError> {
        self.cancelled |= cancelled && !self.exhausted;
        if self.phase == Phase::Start && !self.cancelled {
            return self.start();
        }
        if self.phase == Phase::Measuring {
            return Ok(Effect::Pending);
        }
        if !matches!(self.phase, Phase::Start | Phase::Running) {
            return Err(EmbeddingError::protocol());
        }
        let active = u32::try_from(self.tickets.len()).map_err(|_| EmbeddingError::protocol())?;
        if active >= self.settings.concurrency {
            return Ok(Effect::Pending);
        }
        if !self.exhausted && self.failure.is_none() && !self.cancelled {
            if let Some(effect) = self.plan()? {
                return Ok(effect);
            }
            self.exhausted = true;
        }
        if active > 0 {
            return Ok(Effect::Pending);
        }
        self.phase = Phase::Done;
        if let Some(error) = self.failure.take() {
            return Err(error);
        }
        if self.cancelled {
            return Err(EmbeddingError::Cancelled(Cancellation::Call));
        }
        self.phase = Phase::Collect;
        Ok(Effect::Collect)
    }

    fn start(&mut self) -> Result<Effect, EmbeddingError> {
        if let Some(limit) = self
            .settings
            .max_input_tokens
            .filter(|n| request::token_limit_applies(*n))
        {
            if self.plans.custom {
                self.phase = Phase::Lengths;
                return Ok(Effect::CheckLengths);
            }
            validation::lengths(
                limit,
                self.inputs.iter().map(|i| default_token_estimate(f64::from(i.bytes))),
            )?;
        }
        self.read()
    }

    fn checked(&mut self, rows: Vec<f64>) -> Result<Effect, EmbeddingError> {
        if rows.len() != self.inputs.len() {
            return Err(EmbeddingError::protocol());
        }
        let limit = self.settings.max_input_tokens.ok_or_else(EmbeddingError::protocol)?;
        validation::lengths(limit, rows.into_iter())?;
        self.read()
    }

    fn read(&mut self) -> Result<Effect, EmbeddingError> {
        if let Some(scope) = &self.settings.cache_scope {
            self.phase = Phase::Reads;
            let keys = self
                .inputs
                .iter_mut()
                .map(|input| {
                    let parts = std::mem::take(&mut input.parts);
                    self.settings.profile.cache_key(scope, self.purpose, &parts)
                })
                .collect();
            return Ok(Effect::Read(keys));
        }
        self.phase = Phase::Running;
        self.plans
            .pending
            .extend((0..).zip(&self.inputs).map(|(index, _)| index));
        self.poll(false)
    }

    fn partition(&mut self, rows: Vec<Option<CacheFacts>>) -> Result<Effect, EmbeddingError> {
        if rows.len() != self.inputs.len() {
            return Err(EmbeddingError::protocol());
        }
        for (index, (slot, candidate)) in (0..).zip(self.report.sources.iter_mut().zip(rows)) {
            if candidate.is_some_and(|c| c.space == self.space && c.vector.cacheable(self.settings.profile.dimensions))
            {
                *slot = Some(Source::Cache(index));
                self.cache_hits += 1;
            } else {
                self.plans.pending.push(index);
            }
        }
        self.phase = Phase::Running;
        self.poll(false)
    }
}
