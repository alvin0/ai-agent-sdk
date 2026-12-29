//! Publish one ordered batch after committing the journal transaction.
mod admission;
mod effects;
mod operations;
pub(super) use operations::owned;
mod turn;
use super::{
    Active, JsonSession, Stamp, TurnOutcome,
    history::commit_history,
    response::{self, Response, TerminalFault, public_outcome, response},
};
use crate::run_engine::{
    Effect, Event, Fault, Reason, Step,
    event_queue::{Admission, Delivery, EncodedEvents},
    history_log::Snapshot,
    lifecycle_hooks::handled::Warning as HookFailure,
    observation::{Action, ProviderContext, SpanHandle},
    session_stream::{Delta, EventBatch, Facts as SpanFacts, TurnEnd},
    wire::WireFault,
};
use effects::{Effects, model_messages};
use serde::Serialize;

#[derive(Serialize)]
pub(super) struct Publication<'a> {
    #[serde(rename = "admissionFailure", skip_serializing_if = "Option::is_none")]
    admission_failure: Option<AdmissionFailure>,
    step: Effects<'a>,
    #[serde(rename = "modelToolSlots", skip_serializing_if = "Option::is_none")]
    model_tool_slots: Option<&'a [u32]>,
    #[serde(
        rename = "retireToolTimers",
        skip_serializing_if = "<[crate::run_engine::SlotId]>::is_empty"
    )]
    retire_tool_timers: &'a [crate::run_engine::SlotId],
    /// Hooks of the application that failed. The log of the run tells them.
    #[serde(rename = "hookFailures", skip_serializing_if = "Vec::is_empty")]
    hook_failures: Vec<HookFailure>,
    #[serde(rename = "modelWaitMs", skip_serializing_if = "Option::is_none")]
    model_wait_ms: Option<f64>,
    #[serde(rename = "hookTiming", skip_serializing_if = "Option::is_none")]
    hook_timing: Option<super::hook_timing::Timing>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    finalizing: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    failure: Option<TerminalFault<'a>>,
    #[serde(rename = "hookAborted", skip_serializing_if = "std::ops::Not::not")]
    hook_aborted: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    response: Option<Response<'a>>,
    #[serde(rename = "turnExit", skip_serializing_if = "Option::is_none")]
    turn_exit: Option<turn::Exit<'a>>,
    #[serde(rename = "turnPull", skip_serializing_if = "std::ops::Not::not")]
    turn_pull: bool,
    #[serde(rename = "turnGrant", skip_serializing_if = "Option::is_none")]
    grant: Option<crate::run_engine::session_stream::handoff::Grant>,
    #[serde(skip_serializing_if = "Option::is_none")]
    snapshot: Option<Snapshot<'a>>,
    #[serde(rename = "turnOutcome", skip_serializing_if = "Option::is_none")]
    turn_outcome: Option<TurnOutcome<'a>>,
    #[serde(rename = "eventsReady", skip_serializing_if = "std::ops::Not::not")]
    events_ready: bool,
    /// Somebody reads the events and may react to them before the work of this step.
    #[serde(skip_serializing_if = "Option::is_none")]
    heard: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    handoff: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    notification: Option<&'static str>,
    #[serde(skip)]
    events: Option<EncodedEvents>,
    #[serde(skip)]
    typed: Vec<crate::run_engine::agent::Event>,
    #[serde(skip)]
    delta: Option<Delta<'a>>,
    #[serde(skip)]
    body: Option<Box<crate::run_engine::terminal_packet::Body>>,
    #[serde(rename = "eventAdmission", skip_serializing_if = "Option::is_none")]
    admission: Option<Box<Admission>>,
    #[serde(skip)]
    encoded_history: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    observations: Vec<Action>,
    #[serde(rename = "toolSourceSnapshots", skip_serializing_if = "Option::is_none")]
    tool_source_snapshots: Option<&'a [super::SourceReference]>,
    #[serde(rename = "forgetSpans", skip_serializing_if = "Vec::is_empty")]
    forget_spans: Vec<SpanHandle>,
    #[serde(rename = "providerScope", skip_serializing_if = "Option::is_none")]
    provider_scope: Option<ProviderContext>,
    #[serde(rename = "observationOpening", skip_serializing_if = "std::ops::Not::not")]
    observation_opening: bool,
    #[serde(rename = "observationTraceId", skip_serializing_if = "Option::is_none")]
    observation_trace_id: Option<&'a str>,
    #[serde(rename = "rootCorrelation", skip_serializing_if = "Option::is_none")]
    root_correlation: Option<crate::run_engine::observation::Correlation>,
    #[serde(rename = "estimateUsage", skip_serializing_if = "Option::is_none")]
    estimate_usage: Option<super::usage_policy::Request<'a>>,
}

#[derive(Serialize)]
pub(super) struct AdmissionFailure {
    pub(super) report: serde_json::Value,
    pub(super) code: String,
    pub(super) message: String,
    /// The caller cut off the run. The host throws the reason.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub(super) aborted: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) error: Option<u32>,
}

type OpenDelivery<'a> = (Delivery, Option<(&'a Event, bool)>);

fn send_open<'a>(
    active: &Active,
    step: &Step,
    batch: EventBatch<'a>,
    (at, prior): (&str, bool),
) -> Result<OpenDelivery<'a>, WireFault> {
    let Some(stream) = &active.stream else {
        return Ok((Delivery::default(), None));
    };
    let told = active.run.told_end().map(|outcome| public_outcome(active, outcome));
    let end = active.run.reporting_end().map_or(TurnEnd::Open, TurnEnd::Notice);
    let end = told.as_ref().map_or(end, TurnEnd::Told);
    let mut facts = span_facts(step, (at, batch.1));
    facts.host_failure = facts.host_failure.or_else(|| active.run.reported_failure());
    let delta = if prior { None } else { stream.delta(batch, end, &facts)? };
    let delivery = if let Some((_, true)) = delta {
        Delivery {
            ready: true,
            ..Delivery::default()
        }
    } else {
        stream.send(batch, (active.run.opened.events, end), &facts)?
    };
    Ok((delivery, delta))
}

mod encode;
pub(super) mod packet;

pub(super) use encode::packet;

impl JsonSession {
    pub(super) fn observation_wave<'a>(
        &'a self,
        actions: Vec<Action>,
        forget: Vec<SpanHandle>,
        (opening, trace_id): (bool, &'a str),
    ) -> Publication<'a> {
        Publication {
            observations: actions,
            forget_spans: forget,
            observation_opening: opening,
            observation_trace_id: Some(trace_id),
            ..Publication::control()
        }
    }

    fn effect_snapshot(&self, step: &Step) -> Option<Snapshot<'_>> {
        step.effects
            .iter()
            .any(|effect| {
                matches!(
                    effect,
                    Effect::BeforeStep { .. }
                        | Effect::RequestError { .. }
                        | Effect::CheckpointModel { .. }
                        | Effect::CheckpointTool { .. }
                        | Effect::TerminalHook { .. }
                )
            })
            .then(|| self.log.snapshot())
    }
    fn publication<'a>(
        &'a self,
        step: &'a Step,
        response: Option<Response<'a>>,
        delivery: Delivery,
    ) -> Publication<'a> {
        let snapshot = self.effect_snapshot(step);
        let turn_outcome = step
            .candidate
            .as_ref()
            .zip(self.active.as_ref())
            .map(|(candidate, active)| response::turn_outcome(active, candidate));
        Publication {
            step: Effects {
                plan: effects::Plan::select(
                    &step.effects,
                    (
                        turn_outcome
                            .as_ref()
                            .is_some_and(|turn| matches!(turn.facts.reason, Reason::Aborted)),
                        self.active.as_ref().is_some_and(|run| run.run.cuts_off()),
                    ),
                    self.active.as_ref().and_then(|run| run.model_host.as_ref()),
                ),
                effects: &step.effects,
                sideband: None,
            },
            retire_tool_timers: &step.retire_tool_timers,
            model_tool_slots: step.model_tool_slots.as_deref(),
            model_wait_ms: step.model_wait_ms,
            hook_timing: self
                .config
                .hook_timing
                .and_then(|limits| limits.for_effects(&step.effects)),
            finalizing: self
                .active
                .as_ref()
                .is_some_and(|active| active.run.confirmation_window()),
            encoded_history: self.active.as_ref().is_some_and(|active| active.encoded_history),
            failure: step
                .done
                .as_ref()
                .and_then(|outcome| TerminalFault::from_reason(&outcome.reason)),
            hook_aborted: step.done.as_ref().is_some_and(|outcome| outcome.hook_aborted),
            turn_exit: step
                .done
                .as_ref()
                .filter(|_| response.is_some() && self.terminal_only.is_some())
                .map(|story| turn::Exit::from_terminal(&story.reason)),
            response: response.filter(|_| self.terminal_only != Some(true)),
            snapshot,
            turn_outcome,
            events_ready: self.terminal_only.is_none() && delivery.ready,
            // Only a direct iterator yields before a nonterminal resume. Sinks consume the batch inline.
            turn_pull: self.terminal_only.is_some() && step.done.is_none() && delivery.batch.is_some(),
            grant: delivery
                .inline
                .filter(|_| self.terminal_only.is_some() && step.done.is_none()),
            events: delivery.batch,
            typed: delivery.typed,
            body: delivery.body,
            admission: delivery.admission,
            ..Publication::control()
        }
    }

    pub(super) fn publish<T>(
        &mut self,
        mut step: Step,
        (stamp, prior): (Stamp, Delivery),
        emit: impl FnOnce(Publication<'_>) -> Result<T, WireFault>,
    ) -> Result<T, WireFault> {
        let active = self.active.as_mut().ok_or(WireFault::Run(Fault::Finished))?;
        if !commit_history(&mut self.log, active, &mut step)? {
            step = active.run.publish_with_notices(step).map_err(WireFault::Run)?;
        }
        let binding = self.config.caller_memory.zip(self.memory_policy);
        let projection = super::caller_memory::project_stores(binding, &self.log, &mut active.run, &mut step.effects);
        if let Err(fault) = projection {
            step.events.retain(|event| !matches!(event, Event::StepStart { .. }));
            super::history::history_fault(&self.log, active, &mut step, fault)?;
            step = active.run.publish_with_notices(step).map_err(WireFault::Run)?;
        }
        active.run.history.publish(&mut step.effects);
        effects::count_checkpoints(active, &step.effects);
        let events = std::mem::take(&mut step.events);
        let maintenance = std::mem::take(&mut step.maintenance);
        let at = stamp.at.as_str();
        let publish_sources = std::mem::take(&mut active.publish_source_snapshots);
        if step.done.is_none() {
            response::settle_told_end(active);
            let sent = send_open(active, &step, (&maintenance, &events), (at, prior.ready));
            match sent {
                Ok((ready, delta)) => {
                    let failures = active.run.told.take_warnings();
                    let notification = effects::notification(active, &step.effects, &events);
                    let heard = effects::unheard(&step.effects, &events, active, notification);
                    let handoff = crate::run_engine::abort_moment::handoff(&active.run, &step.effects);
                    let mut packet = self.publication(&step, None, prior.then(ready));
                    packet.delta = packet::attach(self.active.as_deref(), delta);
                    packet.events_ready |= notification.is_some();
                    packet.notification = notification;
                    packet.hook_failures = failures;
                    packet.heard = heard;
                    packet.handoff = handoff;
                    let sources = self.active.as_ref().filter(|_| publish_sources);
                    packet.tool_source_snapshots = sources.map(|a| a.tool_source_snapshots.as_slice());
                    return emit(packet);
                }
                Err(WireFault::Run(Fault::EventBufferOverflow)) => {
                    active.run.finish(&mut step, Reason::EventBufferOverflow);
                    step.effects.clear();
                }
                Err(error) => return Err(error),
            }
        }
        self.finish_step(step, ((&maintenance, &events), stamp, prior), emit)
    }

    pub(super) fn finish_step<T>(
        &mut self,
        mut step: Step,
        (events, stamp, prior): (EventBatch<'_>, Stamp, Delivery),
        emit: impl FnOnce(Publication<'_>) -> Result<T, WireFault>,
    ) -> Result<T, WireFault> {
        let mut active = self.active.take().ok_or(WireFault::Run(Fault::Finished))?;
        response::settle_deliveries(&mut active, step.done.as_ref());
        let failures = active.run.told.take_warnings();
        let encoded = self.publish_terminal((&mut step, &active), (events, &stamp, prior), |mut packet| {
            packet.hook_failures = failures;
            packet.failure = TerminalFault::of_session(&active).or(packet.failure);
            emit(packet)
        });
        self.retain_lifecycle_work(active.run.lifecycle.take());
        self.next_effect = active.run.next_id;
        self.maintenance = active.run.maintenance.take();
        self.history_needs_pairing = active.run.history_needs_pairing;
        self.history = active.run.history;
        // Aborted or failed delivery can leave a model packet unread.
        if encoded.is_err() || !matches!(step.done.as_ref().map(|o| &o.reason), Some(Reason::Completed)) {
            self.history.begin_projection(false);
        }
        self.waiting = active.run.injected;
        encoded
    }

    fn publish_terminal<T>(
        &self,
        (step, active): (&mut Step, &Active),
        (events, stamp, prior): (EventBatch<'_>, &Stamp, Delivery),
        emit: impl FnOnce(Publication<'_>) -> Result<T, WireFault>,
    ) -> Result<T, WireFault> {
        step.marker_reply |= active.run.replied_marker();
        let story = step.done.as_ref().ok_or(WireFault::Run(Fault::Finished))?;
        let terminal = response(active, story, stamp);
        let mut ready = if let Some(stream) = &active.stream {
            if matches!(story.reason, Reason::EventBufferOverflow) {
                stream.close()?;
                return emit(self.publication(
                    step,
                    Some(terminal),
                    Delivery {
                        ready: true,
                        batch: prior.batch,
                        ..Delivery::default()
                    },
                ));
            }
            match stream.send(
                events,
                (active.run.opened.events, TurnEnd::Over(&terminal.outcome)),
                &span_facts(step, (&stamp.at, events.1)),
            ) {
                Ok(ready) => ready,
                Err(WireFault::Run(Fault::EventBufferOverflow)) => {
                    stream.close()?;
                    step.done.as_mut().ok_or(WireFault::Run(Fault::Finished))?.reason = Reason::EventBufferOverflow;
                    let outcome = step.done.as_ref().ok_or(WireFault::Run(Fault::Finished))?;
                    return emit(self.publication(
                        step,
                        Some(response(active, outcome, stamp)),
                        Delivery {
                            ready: true,
                            batch: prior.batch,
                            ..Delivery::default()
                        },
                    ));
                }
                Err(error) => return Err(error),
            }
        } else {
            Delivery::default()
        };
        if let Some(admission) = &mut ready.admission {
            let failed = active.run.outcome(Reason::EventBufferOverflow, Default::default());
            admission.report =
                Some(serde_json::to_value(response(active, &failed, stamp).report).map_err(WireFault::Output)?);
        }
        emit(self.publication(step, Some(terminal), prior.then(ready)))
    }
}

pub(super) fn span_facts<'a>(step: &'a Step, (at, events): (&'a str, &'a [Event])) -> SpanFacts<'a> {
    let assistant = events.iter().rev().find_map(|event| {
        if let Event::AssistantMessage {
            message,
            by_model: true,
        } = event
        {
            return Some(message.as_ref());
        }
        None
    });
    let assistant = assistant.or(step.reply.as_deref());
    SpanFacts {
        at,
        outside: (step.opening_events, step.closing_events),
        effects: &step.effects,
        model: step.model.as_ref().filter(|_| !step.unvalidated),
        assistant,
        marker_reply: step.marker_reply,
        host_failure: step.host_failure.as_ref(),
        oversized: step.oversized.as_deref(),
    }
}
