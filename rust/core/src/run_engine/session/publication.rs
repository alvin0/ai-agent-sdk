//! Publish one ordered batch after committing the journal transaction.
mod effects;
mod operations;
mod turn;
use super::{
    Active, JsonSession, Stamp, TurnOutcome,
    history::commit_history,
    response::{self, Response, TerminalFault, response},
};
use crate::run_engine::{
    Effect, Event, Fault, Reason, Step,
    event_queue::{Admission, Delivery, EncodedEvents},
    history_log::Snapshot,
    observation::{Action, ProviderContext, SpanHandle},
    session_stream::{EventBatch, Facts as SpanFacts},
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
    #[serde(rename = "detachedAround", skip_serializing_if = "Option::is_none")]
    detached_around: Option<&'a crate::run_engine::around_detached::Ticket>,
    #[serde(rename = "modelWaitMs", skip_serializing_if = "Option::is_none")]
    model_wait_ms: Option<f64>,
    #[serde(rename = "hookTiming", skip_serializing_if = "Option::is_none")]
    hook_timing: Option<super::hook_timing::Timing>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    finalizing: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    failure: Option<TerminalFault<'a>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    response: Option<Response<'a>>,
    #[serde(rename = "turnExit", skip_serializing_if = "Option::is_none")]
    turn_exit: Option<turn::Exit<'a>>,
    #[serde(rename = "turnPull", skip_serializing_if = "std::ops::Not::not")]
    turn_pull: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    snapshot: Option<Snapshot<'a>>,
    #[serde(rename = "turnOutcome", skip_serializing_if = "Option::is_none")]
    turn_outcome: Option<TurnOutcome<'a>>,
    #[serde(rename = "eventsReady", skip_serializing_if = "std::ops::Not::not")]
    events_ready: bool,
    #[serde(skip)]
    events: Option<EncodedEvents>,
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
struct AdmissionFailure {
    report: serde_json::Value,
    code: &'static str,
    message: String,
}

impl<'a> Publication<'a> {
    pub(super) fn admission(effects: &'a [Effect]) -> Self {
        Self {
            step: Effects {
                plan: None,
                effects,
                sideband: None,
            },
            ..Self::control()
        }
    }

    pub(super) fn admission_rejection(code: &'static str, message: String, report: serde_json::Value) -> Self {
        Self {
            turn_pull: true,
            admission_failure: Some(AdmissionFailure { code, message, report }),
            ..Self::control()
        }
    }
    fn control() -> Self {
        Self {
            admission_failure: None,
            step: Effects {
                plan: None,
                effects: &[],
                sideband: None,
            },
            retire_tool_timers: &[],
            model_tool_slots: None,
            detached_around: None,
            model_wait_ms: None,
            hook_timing: None,
            finalizing: false,
            failure: None,
            response: None,
            turn_exit: None,
            turn_pull: false,
            snapshot: None,
            turn_outcome: None,
            events: None,
            body: None,
            admission: None,
            events_ready: false,
            encoded_history: false,
            observations: Vec::new(),
            tool_source_snapshots: None,
            forget_spans: Vec::new(),
            provider_scope: None,
            observation_opening: false,
            observation_trace_id: None,
            root_correlation: None,
            estimate_usage: None,
        }
    }
}

mod encode;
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
                    turn_outcome
                        .as_ref()
                        .is_some_and(|turn| matches!(turn.facts.reason, Reason::Aborted)),
                    self.active.as_ref().and_then(|run| run.model_host.as_ref()),
                ),
                effects: &step.effects,
                sideband: None,
            },
            retire_tool_timers: &step.retire_tool_timers,
            model_tool_slots: step.model_tool_slots.as_deref(),
            detached_around: step.detached_around.as_ref(),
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
            turn_exit: step
                .done
                .as_ref()
                .filter(|_| response.is_some() && self.terminal_only.is_some())
                .map(|story| turn::Exit::from_terminal(&story.reason)),
            response: response.filter(|_| self.terminal_only != Some(true)),
            snapshot,
            turn_outcome,
            events_ready: self.terminal_only.is_none() && delivery.ready,
            // Only a direct iterator must yield before the next resume.
            // A sink consumes the same batch inline. Terminal dispositions
            // already end delivery on both paths.
            turn_pull: self.terminal_only.is_some() && step.done.is_none() && delivery.batch.is_some(),
            events: delivery.batch,
            body: delivery.body,
            admission: delivery.admission,
            ..Publication::control()
        }
    }

    pub(super) fn publish<T>(
        &mut self,
        mut step: Step,
        (stamp, opening, prior): (Stamp, bool, Delivery),
        emit: impl FnOnce(Publication<'_>) -> Result<T, WireFault>,
    ) -> Result<T, WireFault> {
        let active = self.active.as_mut().ok_or(WireFault::Run(Fault::Finished))?;
        commit_history(&mut self.log, active, &mut step)?;
        active.run.history.publish(&mut step.effects);
        if let Some(ticket) = &mut step.detached_around {
            self.detached_around.retain(ticket)?;
        }
        if let Some(team) = &mut active.team_reporting
            && step
                .effects
                .iter()
                .any(|effect| matches!(effect, Effect::Model { .. } | Effect::DispatchModel { .. }))
            && !active.run.config.hooks.checkpoints_model()
        {
            team.model_checkpoints += 1;
        }
        let events = std::mem::take(&mut step.events);
        let maintenance = std::mem::take(&mut step.maintenance);
        let at = stamp.at.as_str();
        let publish_sources = std::mem::take(&mut active.publish_source_snapshots);
        if step.done.is_none() {
            let sent = active.stream.as_ref().map_or(Ok(Delivery::default()), |stream| {
                stream.send(
                    (&maintenance, &events),
                    (opening, None),
                    &span_facts(&step, (at, &events)),
                )
            });
            match sent {
                Ok(ready) => {
                    let mut packet = self.publication(&step, None, prior.then(ready));
                    packet.tool_source_snapshots = self
                        .active
                        .as_ref()
                        .filter(|_| publish_sources)
                        .map(|active| active.tool_source_snapshots.as_slice());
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
        if let Some(outcome) = &step.done {
            response::finalize_team_report(&mut active, outcome);
        }
        if let Some(observer) = &active.observation {
            let delivery = observer.delivery();
            for model in &mut active.model_calls {
                model.delivery.clone_from(&delivery);
            }
        }
        let encoded = self.publish_terminal((&mut step, &active), (events, &stamp, prior), |mut packet| {
            if let Some(failure) = active.runtime_memory.failure {
                let (code, message) = failure.information();
                packet.failure = Some(TerminalFault::Memory { code, message });
            } else if active.sealed {
                packet.failure = Some(TerminalFault::RuntimeAborted);
            }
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
        let story = step.done.as_ref().ok_or(WireFault::Run(Fault::Finished))?;
        let terminal = response(active, story, stamp);
        let mut ready = if let Some(stream) = &active.stream {
            if matches!(story.reason, Reason::EventBufferOverflow | Reason::HistoryLimit { .. }) {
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
                (false, Some(&terminal.outcome)),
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
        if let Event::AssistantMessage { message } = event {
            return Some(message.as_ref());
        }
        None
    });
    SpanFacts {
        at,
        effects: &step.effects,
        model: step.model.as_ref().filter(|_| !step.unvalidated),
        assistant,
        marker_reply: step.marker_reply,
        host_failure: step.host_failure.as_ref(),
    }
}
