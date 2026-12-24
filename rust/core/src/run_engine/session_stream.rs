mod program;
mod spans;
pub(super) use program::ProgramTrace;

use super::{
    Event, Fault, RunEvents,
    event_queue::{BatchMode, Delivery},
    protocol::Maintenance,
    session::{PublicOutcome, TurnOutcome},
    trace::{SpanRef, Trace},
    wire::WireFault,
};
use serde::{Deserialize, Serialize};
use std::cell::RefCell;

pub(super) use spans::{Details, Facts};
use spans::{Span, Spans};

pub(super) type EventBatch<'a> = (&'a [Maintenance], &'a [Event]);

#[derive(Clone, Copy, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub(in crate::run_engine) enum Surface {
    #[default]
    Agent,
    AgentInline,
    Turn,
}

pub(super) struct StreamDelivery {
    queue: RunEvents,
    max_turns: Option<u64>,
    mode: super::deep::Mode,
    surface: Surface,
    spans: RefCell<Spans>,
}

#[derive(Serialize)]
#[serde(untagged)]
enum Frame<'a> {
    Core {
        #[serde(flatten)]
        event: &'a Event,
        trace: SpanRef,
    },
    Maintenance {
        #[serde(flatten)]
        event: &'a Maintenance,
        trace: SpanRef,
    },
    Untraced(&'a Event),
    Span(Span<'a>),
    Tool(spans::ToolFrame<'a>),
    Lifecycle(Marker<'a>),
}

#[derive(Serialize)]
#[serde(tag = "type", rename_all = "kebab-case", rename_all_fields = "camelCase")]
enum Marker<'a> {
    AgentStart {
        mode: &'static str,
        max_turns: TurnLimit,
    },
    TurnEnd {
        outcome: &'a TurnOutcome<'a>,
        trace: SpanRef,
    },
    AgentEnd {
        outcome: &'a PublicOutcome<'a>,
    },
}

#[derive(Serialize)]
#[serde(untagged)]
enum TurnLimit {
    Auto(&'static str),
    Number(u64),
}

impl StreamDelivery {
    pub(super) fn new(
        queue: RunEvents,
        (trace_id, span_id): (String, String),
        (model, max_turns, mode): (String, Option<u64>, super::deep::Mode),
        mut details: Details,
    ) -> Result<Self, Fault> {
        let trace = Trace::admit(trace_id, span_id, details.parent_span_id.take())?;
        Ok(Self {
            queue,
            max_turns,
            mode,
            surface: details.surface,
            spans: RefCell::new(Spans::new(trace, model, details)),
        })
    }

    pub(super) fn request_batch(&self) -> Result<(), WireFault> {
        self.queue.request_batch()
    }

    pub(super) fn close(&self) -> Result<(), WireFault> {
        self.queue.close(false).map_err(WireFault::Run)
    }

    pub(super) fn send<'a>(
        &'a self,
        events: EventBatch<'a>,
        (opening, outcome): (bool, Option<&'a PublicOutcome<'a>>),
        facts: &Facts<'a>,
    ) -> Result<Delivery, WireFault> {
        let mut output = Vec::new();
        let mut spans = self
            .spans
            .try_borrow_mut()
            .map_err(|_| WireFault::Run(Fault::HostFailure))?;
        if outcome.is_some_and(|outcome| refused(&outcome.turn.facts.reason, opening)) {
            return self.queue.publish(&output, true, self.batch_mode());
        }
        if opening {
            if self.surface != Surface::Turn {
                output.push(Frame::Lifecycle(Marker::AgentStart {
                    mode: self.mode.name(),
                    max_turns: self.max_turns.map_or(TurnLimit::Auto("auto"), TurnLimit::Number),
                }));
            }
            output.push(Frame::Span(spans.root_start(facts.at)));
        }
        spans.maintenance(events.0, facts.at, &mut output)?;
        spans.events(events.1, facts, &mut output)?;
        if let Some(outcome) = outcome {
            if let Some(failure) = over_ledger(&outcome.turn.facts.reason) {
                spans.refuse_chat(failure, facts, &mut output);
                return self.queue.publish(&output, true, self.batch_mode());
            }
            spans.root_end(facts, outcome.turn.facts, &mut output);
            if matches!(outcome.turn.facts.reason, super::Reason::HostFailure { .. }) {
                return self.queue.publish(&output, true, self.batch_mode());
            }
            output.push(Frame::Lifecycle(Marker::TurnEnd {
                outcome: &outcome.turn,
                trace: spans.root().clone(),
            }));
            if self.surface != Surface::Turn {
                output.push(Frame::Lifecycle(Marker::AgentEnd { outcome }));
            }
        }
        self.queue.publish_batch(
            &output,
            (outcome.is_some(), self.batch_mode()),
            Some(outcome.map_or("", |o| &*o.turn.facts.text)),
        )
    }

    const fn batch_mode(&self) -> BatchMode {
        match self.surface {
            Surface::Agent => BatchMode::Buffered,
            Surface::AgentInline | Surface::Turn => BatchMode::Inline,
        }
    }
}

/// A run that never began has no events.
fn refused(reason: &super::Reason, opening: bool) -> bool {
    matches!(reason, super::Reason::Error { failure } if failure.code == "INVALID_RUN_INPUT")
        || (opening && over_ledger(reason).is_some())
}

/// The events of a run stop where its ledger refuses more work.
fn over_ledger(reason: &super::Reason) -> Option<&super::ModelFailure> {
    match reason {
        super::Reason::Error { failure } => Some(failure).filter(|it| it.code == super::ModelFailure::OVER_LEDGER),
        _ => None,
    }
}
