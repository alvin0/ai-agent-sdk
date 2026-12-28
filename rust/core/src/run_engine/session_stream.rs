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

impl Surface {
    pub(super) const fn batch_mode(self) -> BatchMode {
        match self {
            Self::Agent => BatchMode::Buffered,
            Self::AgentInline | Self::Turn => BatchMode::Inline,
        }
    }

    /// A plain turn knows no deep answer, so its text keeps the marker of one.
    pub(super) const fn shows_literal_text(self) -> bool {
        matches!(self, Self::Turn)
    }

    pub(super) const fn missing_usage(self) -> super::token_budget::MissingUsage {
        use super::token_budget::MissingUsage;
        match self {
            Self::Agent => MissingUsage::Stop,
            Self::AgentInline | Self::Turn => MissingUsage::CountKnown,
        }
    }
}

pub(super) struct StreamDelivery {
    queue: RunEvents,
    max_turns: Option<u64>,
    mode: super::deep::Mode,
    pub(super) surface: Surface,
    spans: RefCell<Spans>,
}

/// How much of the end of a run its consumer hears.
#[derive(Clone, Copy)]
pub(super) enum TurnEnd<'a> {
    Open,
    Notice(&'a super::Outcome),
    /// The turn is over, but a hook of the session still runs.
    Told(&'a PublicOutcome<'a>),
    Over(&'a PublicOutcome<'a>),
}

impl<'a> TurnEnd<'a> {
    const fn outcome(self) -> Option<&'a PublicOutcome<'a>> {
        match self {
            Self::Open | Self::Notice(_) => None,
            Self::Told(outcome) | Self::Over(outcome) => Some(outcome),
        }
    }

    const fn is_over(self) -> bool {
        matches!(self, Self::Over(_))
    }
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
    pub(super) fn team_tools(&self, names: impl Iterator<Item = String>) {
        self.spans.borrow_mut().team_tools(names);
    }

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
        (started, end): (bool, TurnEnd<'a>),
        facts: &Facts<'a>,
    ) -> Result<Delivery, WireFault> {
        let outcome = end.outcome();
        let mut output = Vec::new();
        let mut spans = self
            .spans
            .try_borrow_mut()
            .map_err(|_| WireFault::Run(Fault::HostFailure))?;
        if let Some(frame) = text_frame(&spans, events, end, facts) {
            return self.queue.publish_batch(&[frame], (false, self.batch_mode()), Some(""));
        }
        let maintenance = events.0;
        let early = first_traced(spans.begun(), started, facts.outside.0, events.1.len());
        let (early, events) = events.1.split_at(early);
        output.extend(early.iter().map(Frame::Untraced));
        let refused = outcome.is_some_and(|outcome| refused(&outcome.turn.facts.reason));
        if spans.begins(started && !refused) {
            if self.surface != Surface::Turn {
                output.push(Frame::Lifecycle(Marker::AgentStart {
                    mode: self.mode.name(),
                    max_turns: self.max_turns.map_or(TurnLimit::Auto("auto"), TurnLimit::Number),
                }));
            }
            output.push(Frame::Span(spans.root_start(facts.at)));
        }
        if outcome.is_some() && !spans.begun() {
            return self.queue.publish(&output, true, self.batch_mode());
        }
        spans.maintenance(maintenance, facts.at, &mut output)?;
        let (events, late) = events.split_at(events.len().saturating_sub(facts.outside.1));
        spans.events(events, facts, &mut output)?;
        spans.report_end(facts, end, &mut output);
        if let Some(outcome) = outcome.filter(|_| spans.ends()) {
            if let Some(failure) = over_ledger(&outcome.turn.facts.reason) {
                spans.refuse_chat(failure, facts, &mut output);
                return self.queue.publish(&output, true, self.batch_mode());
            }
            spans.root_end(facts, outcome.turn.facts, &mut output);
            let ends = late.iter().position(ends_session).unwrap_or(late.len());
            let (late, farewell) = late.split_at(ends);
            output.extend(late.iter().map(Frame::Untraced));
            if breaks_off(outcome.turn.facts) {
                output.extend(farewell.iter().map(Frame::Untraced));
                return self.queue.publish(&output, true, self.batch_mode());
            }
            output.push(Frame::Lifecycle(Marker::TurnEnd {
                outcome: &outcome.turn,
                trace: spans.root().clone(),
            }));
            if self.surface != Surface::Turn {
                output.push(Frame::Lifecycle(Marker::AgentEnd { outcome }));
            }
            output.extend(farewell.iter().map(Frame::Untraced));
        } else if outcome.is_some() {
            output.extend(late.iter().map(Frame::Untraced));
        }
        self.queue.publish_batch(
            &output,
            (end.is_over(), self.batch_mode()),
            Some(outcome.map_or("", |o| &*o.turn.facts.text)),
        )
    }

    const fn batch_mode(&self) -> BatchMode {
        self.surface.batch_mode()
    }
}

// Events before the start of a run belong to no span.
fn first_traced(begun: bool, started: bool, outside: usize, count: usize) -> usize {
    match (begun, started) {
        (true, _) => 0,
        (false, true) => outside.min(count),
        (false, false) => count,
    }
}

// An open chat continuing with a pull has no span boundaries to emit.
fn text_frame<'a>(spans: &Spans, batch: EventBatch<'a>, end: TurnEnd<'_>, facts: &Facts<'_>) -> Option<Frame<'a>> {
    let ([], [event @ Event::TextDelta { .. }]) = batch else {
        return None;
    };
    if !spans.begun() || !matches!(end, TurnEnd::Open) {
        return None;
    }
    let Facts {
        effects: [super::Effect::Pull { .. }],
        outside: (0, 0),
        model: None,
        assistant: None,
        host_failure: None,
        oversized: None,
        ..
    } = facts
    else {
        return None;
    };
    Some(Frame::Core {
        event,
        trace: spans.model_trace(),
    })
}

/// The last word of a session comes behind the end of its last run.
fn ends_session(event: &Event) -> bool {
    matches!(event, Event::HookSystemMessage { hook_event_name, .. } if *hook_event_name == "SessionEnd")
}

/// The events of a run stop where an error of a callback ends it.
fn breaks_off(outcome: &super::Outcome) -> bool {
    outcome.hook_aborted || outcome.broke_off.is_some() || outcome.reason.is_thrown()
}

/// Whether the end of the turn is an event of its own.
pub(super) fn tells_end(outcome: &super::Outcome) -> bool {
    !refused(&outcome.reason) && !breaks_off(outcome)
}

/// A run that never began has no events.
fn refused(reason: &super::Reason) -> bool {
    matches!(reason, super::Reason::Error { failure } if failure.code == "INVALID_RUN_INPUT")
        || over_ledger(reason).is_some()
}

/// The events of a run stop where its ledger refuses more work.
fn over_ledger(reason: &super::Reason) -> Option<&super::ModelFailure> {
    match reason {
        super::Reason::Error { failure } => Some(failure).filter(|it| it.code == super::ModelFailure::OVER_LEDGER),
        _ => None,
    }
}
