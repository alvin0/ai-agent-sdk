//! The run retains span identities and delivery evidence. Host effects invoke the observer.
mod events;
mod fallback;
pub(in crate::run_engine) mod hooks;
mod receipts;
pub(in crate::run_engine) mod record;
mod sequence;
pub(super) mod wave;

use crate::run_engine::{
    report::{Delivery, DeliveryMode, Status},
    session::Stamp,
};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::{collections::BTreeMap, sync::Arc};

pub(super) use events::{Action, Correlation, Event, Name, Phase, Resource, SpanHandle};
pub(super) use receipts::CaptureReply;
use receipts::{CaptureTicket, Tracker};
use sequence::Sequence;
pub(super) use sequence::{Lease, LeaseReceipt};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Config {
    resource: Resource,
    mode: DeliveryMode,
    parent: Option<Correlation>,
    failure: Option<Value>,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case", rename_all_fields = "camelCase")]
pub(super) enum SpanReply {
    Open {
        handle: SpanHandle,
        correlation: Box<Correlation>,
        traceparent: String,
    },
    End {
        handle: SpanHandle,
    },
    SpanFailed {
        handle: SpanHandle,
        error: Value,
    },
}

enum SpanReceipt {
    Open(Box<Correlation>, String),
    End,
    Failed(Value),
}

impl SpanReply {
    fn split(self) -> (SpanHandle, SpanReceipt) {
        match self {
            Self::Open {
                handle,
                correlation,
                traceparent,
            } => (handle, SpanReceipt::Open(correlation, traceparent)),
            Self::End { handle } => (handle, SpanReceipt::End),
            Self::SpanFailed { handle, error } => (handle, SpanReceipt::Failed(error)),
        }
    }
}

#[derive(Debug)]
pub(super) enum Fault {
    InvalidSpanReceipt,
    InvalidSpanHandle,
    Exhausted,
    Capture(receipts::Fault),
    Sequence(sequence::Fault),
}

impl Fault {
    pub(super) fn run_fault(self) -> crate::run_engine::Fault {
        use crate::run_engine::Fault as Run;
        match self {
            Self::Exhausted | Self::Sequence(sequence::Fault::Exhausted) => Run::IdExhausted,
            Self::Capture(receipts::Fault::AlreadyPending) | Self::Sequence(sequence::Fault::Pending) => {
                Run::CompletionOrder
            }
            Self::InvalidSpanReceipt
            | Self::InvalidSpanHandle
            | Self::Capture(receipts::Fault::ReceiptCount | receipts::Fault::WrongEvent)
            | Self::Sequence(
                sequence::Fault::MissingLease | sequence::Fault::StaleLease | sequence::Fault::InvalidSequence,
            ) => Run::CompletionKind,
        }
    }
}

enum SpanState {
    Opening,
    Active,
    Ending,
}

struct Span {
    name: Name,
    correlation: Correlation,
    started: f64,
    state: SpanState,
}

type SpanFields = Map<String, Value>;
/// A span that ends, what it says and whether it ends the run.
type Closing = (SpanHandle, Status, SpanFields, bool);

pub(super) struct Observation {
    resource: Arc<Resource>,
    run_id: String,
    trace_id: String,
    parent: Option<Correlation>,
    origin: f64,
    delivery: Tracker,
    sequence: Sequence,
    next_span: u32,
    spans: BTreeMap<SpanHandle, Span>,
    pending_spans: Vec<SpanHandle>,
}

impl Observation {
    pub(super) fn new(config: Config, (run_id, trace_id): (String, String), origin: f64) -> Self {
        let mut delivery = Tracker::new(config.mode);
        if let Some(error) = config.failure {
            delivery.failure(error);
        }
        Self {
            resource: Arc::new(config.resource),
            run_id,
            trace_id,
            parent: config.parent,
            origin,
            delivery,
            sequence: Sequence::default(),
            next_span: 0,
            spans: BTreeMap::new(),
            pending_spans: Vec::new(),
        }
    }

    pub(super) fn open(
        &mut self,
        name: Name,
        (parent, fields): (Option<SpanHandle>, SpanFields),
        stamp: &Stamp,
    ) -> Result<(SpanHandle, Action), Fault> {
        let upstream = parent
            .map(|handle| self.correlation(handle))
            .transpose()?
            .or(self.parent.as_ref());
        let handle = SpanHandle(self.next_span);
        let fallback = fallback::correlation((&self.run_id, &self.trace_id), upstream, handle, &fields);
        let action = Action::Open {
            handle,
            input: Box::new(events::Open {
                name,
                run_id: self.run_id.clone(),
                parent: upstream.cloned(),
                correlation: fields,
                started_at: stamp.at.clone(),
                monotonic_ms: stamp.monotonic_ms,
            }),
        };
        let span = Span {
            name,
            correlation: fallback,
            started: stamp.monotonic_ms,
            state: SpanState::Opening,
        };
        self.next_span = self.next_span.checked_add(1).ok_or(Fault::Exhausted)?;
        self.spans.insert(handle, span);
        self.pending_spans.push(handle);
        Ok((handle, action))
    }

    pub(super) fn correlation(&self, handle: SpanHandle) -> Result<&Correlation, Fault> {
        let span = self.spans.get(&handle).ok_or(Fault::InvalidSpanHandle)?;
        if matches!(span.state, SpanState::Opening) {
            return Err(Fault::InvalidSpanHandle);
        }
        Ok(&span.correlation)
    }

    pub(super) fn elapsed(&self, handle: SpanHandle, stamp: &Stamp) -> Result<f64, Fault> {
        let span = self.spans.get(&handle).ok_or(Fault::InvalidSpanHandle)?;
        Ok((stamp.monotonic_ms - span.started).max(0.0))
    }

    pub(super) fn end(&mut self, handle: SpanHandle, status: Status, stamp: &Stamp) -> Result<Action, Fault> {
        let span = self.spans.get_mut(&handle).ok_or(Fault::InvalidSpanHandle)?;
        if !matches!(span.state, SpanState::Active) {
            return Err(Fault::InvalidSpanHandle);
        }
        span.state = SpanState::Ending;
        self.pending_spans.push(handle);
        Ok(Action::End {
            handle,
            status,
            ended_at: stamp.at.clone(),
            monotonic_ms: stamp.monotonic_ms,
        })
    }

    fn receive_wave(&mut self, spans: Vec<SpanReply>, captures: Vec<CaptureReply>) -> Result<Vec<SpanHandle>, Fault> {
        self.delivery.validate(&captures).map_err(Fault::Capture)?;
        let forget = self.receive_spans(spans)?;
        self.delivery.receive(captures);
        Ok(forget)
    }

    fn receive_spans(&mut self, replies: Vec<SpanReply>) -> Result<Vec<SpanHandle>, Fault> {
        let staged: Vec<_> = replies.into_iter().map(SpanReply::split).collect();
        if self.pending_spans.len() != staged.len()
            || !self
                .pending_spans
                .iter()
                .zip(&staged)
                .all(|(expected, (handle, reply))| {
                    expected == handle
                        && self
                            .spans
                            .get(handle)
                            .is_some_and(|span| valid_reply(&span.state, reply))
                })
        {
            return Err(Fault::InvalidSpanReceipt);
        }
        self.pending_spans.clear();
        let mut forget = Vec::new();
        for (handle, receipt) in staged {
            if !self.receive_span(handle, receipt)? {
                forget.push(handle);
            }
        }
        Ok(forget)
    }

    fn receive_span(&mut self, handle: SpanHandle, receipt: SpanReceipt) -> Result<bool, Fault> {
        let span = self.spans.get_mut(&handle).ok_or(Fault::InvalidSpanHandle)?;
        if matches!(span.state, SpanState::Ending) {
            self.spans.remove(&handle);
            return Ok(true);
        }
        span.state = SpanState::Active;
        match receipt {
            SpanReceipt::Open(correlation, parent) if correlation.validate(&self.run_id, &parent) => {
                span.correlation = *correlation;
                Ok(true)
            }
            SpanReceipt::Open(_, _) => {
                self.delivery.failure(json!({
                    "type": "TypeError", "message": "observation backend returned an invalid run span",
                }));
                Ok(false)
            }
            SpanReceipt::Failed(error) => {
                self.delivery.failure(error);
                Ok(false)
            }
            SpanReceipt::End => Err(Fault::InvalidSpanReceipt),
        }
    }

    pub(super) fn event(
        &mut self,
        handle: SpanHandle,
        (phase, stamp): (Phase, &Stamp),
        data: Map<String, Value>,
    ) -> Result<events::Event, Fault> {
        let span = self.spans.get(&handle).ok_or(Fault::InvalidSpanHandle)?;
        if matches!(span.state, SpanState::Opening) {
            return Err(Fault::InvalidSpanHandle);
        }
        Ok(events::Event::critical(
            self.sequence.observation(&self.run_id).map_err(Fault::Sequence)?,
            (span.name, phase),
            (stamp.at.clone(), (stamp.monotonic_ms - self.origin).max(0.0)),
            (Arc::clone(&self.resource), span.correlation.clone(), data),
        ))
    }

    pub(super) fn capture(&mut self, events: Vec<(events::Event, bool)>) -> Result<Vec<Action>, Fault> {
        self.delivery
            .reserve(
                events
                    .iter()
                    .map(|(event, checkpoint)| CaptureTicket {
                        event_id: event.event_id.clone(),
                        checkpoint: *checkpoint,
                    })
                    .collect(),
            )
            .map_err(Fault::Capture)?;
        Ok(events
            .into_iter()
            .map(|(event, checkpoint)| Action::Capture {
                event: Box::new(event),
                checkpoint,
            })
            .collect())
    }

    fn close_batch(&mut self, entries: Vec<Closing>, stamp: &Stamp, actions: &mut Vec<Action>) -> Result<(), Fault> {
        self.close_each(entries.into_iter().map(|entry| (entry, stamp)).collect(), actions)
    }

    /// End spans that each have their own time.
    fn close_each(&mut self, entries: Vec<(Closing, &Stamp)>, actions: &mut Vec<Action>) -> Result<(), Fault> {
        if entries.is_empty() {
            return Ok(());
        }
        let mut pending = Vec::with_capacity(entries.len());
        for ((span, status, mut data, terminal), stamp) in entries {
            let duration_ms = self.elapsed(span, stamp)?;
            let action = self.end(span, status, stamp)?;
            data.insert("status".into(), json!(status));
            data.insert("durationMs".into(), json!(duration_ms));
            let event = self.event(span, (Phase::End, stamp), data)?;
            let checkpoint = terminal && self.delivery.mode() != DeliveryMode::Operational;
            pending.push(CaptureTicket {
                event_id: event.event_id.clone(),
                checkpoint,
            });
            actions.extend([
                action,
                Action::Capture {
                    event: Box::new(event),
                    checkpoint,
                },
            ]);
        }
        self.delivery.reserve(pending).map_err(Fault::Capture)
    }

    pub(super) fn provider_context(&mut self, handle: SpanHandle) -> Result<ProviderContext, Fault> {
        let correlation = self.correlation(handle)?.clone();
        let lease = self.sequence.lend().map_err(Fault::Sequence)?;
        Ok(ProviderContext {
            correlation,
            lease,
            monotonic_origin: self.origin,
        })
    }

    pub(super) fn receive_provider(&mut self, receipt: LeaseReceipt, evidence: Option<&Delivery>) -> Result<(), Fault> {
        self.sequence.receive(receipt).map_err(Fault::Sequence)?;
        if let Some(evidence) = evidence {
            self.delivery.merge_model(evidence);
        }
        Ok(())
    }

    pub(super) fn merge_provider_evidence(&mut self, delivery: &Delivery) {
        self.delivery.merge_model(delivery);
    }

    pub(super) fn report(&self) -> Delivery {
        self.delivery.summary()
    }

    pub(super) fn audit_failed(&self) -> bool {
        self.delivery.audit_failed()
    }
}

fn valid_reply(state: &SpanState, receipt: &SpanReceipt) -> bool {
    match state {
        SpanState::Opening => matches!(receipt, SpanReceipt::Open(..) | SpanReceipt::Failed(_)),
        SpanState::Active => false,
        SpanState::Ending => matches!(receipt, SpanReceipt::End | SpanReceipt::Failed(_)),
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct ProviderContext {
    pub(super) correlation: Correlation,
    pub(super) lease: Lease,
    pub(super) monotonic_origin: f64,
}
