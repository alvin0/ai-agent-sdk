//! A lifecycle stop or an abort can precede turn admission. Preserve the original
//! run identity and clocks without opening an artificial model turn.
use super::{
    AdmissionFault, Fault, Host, JsonSession, Pending, Start, WireFault, farewell::Leave, publication,
    unheard::Rejected,
};
use crate::run_engine::{
    ModelFailure, Reason,
    event_queue::Delivery as Events,
    lifecycle_hooks::{admission::Delivery as HookDelivery, handled::Warning},
    observation::record::Record,
    report::{Delivery, Ledger, OperationCounts, OperationTally, RunReport, Status, UsageReport, usage_diagnostics},
    session::{RunEvents, Stamp, observe},
    session_stream::Surface,
    usage::Usage,
};

pub(super) struct AdmissionClock {
    run_id: String,
    trace_id: String,
    start: Stamp,
    pub(super) end: Stamp,
    pub(super) typed: bool,
    hook_message_events: bool,
    surface: Surface,
    refused: Refused,
    cleanup: Option<(super::EffectId, Box<crate::run_engine::session::AbortStep>)>,
}

/// What the hooks did before one of them refused the run.
#[derive(Default)]
struct Refused {
    member: Option<crate::run_engine::lifecycle_hooks::dispatch::Member>,
    delivery: HookDelivery,
    queue: Option<RunEvents>,
    prompted: bool,
    observer: Option<Box<observe::Run>>,
}

/// Why a run ends before its turn.
pub(super) enum Refusal {
    Skills(u32),
    Stopped(String),
    RouteDenied(String),
    /// The caller cut it off. The code is that of its reason.
    Aborted(Option<String>),
}

impl AdmissionClock {
    pub(super) fn open(input: &Start) -> Self {
        Self {
            run_id: input.run_id.clone(),
            trace_id: input.report_trace_id.as_ref().unwrap_or(&input.trace_id).clone(),
            start: input.stamp.clone(),
            end: input.stamp.clone(),
            typed: input.trace_details.typed,
            hook_message_events: input.trace_details.hook_message_events,
            surface: input.trace_details.surface,
            refused: Refused::default(),
            cleanup: None,
        }
    }

    /// Keep what the hooks did when the run does not start.
    fn close(&mut self, mut pending: Pending, registry: &crate::run_engine::lifecycle_hooks::dispatch::Registry) {
        let observer = observe::open_for_start(&mut pending.start, &self.trace_id);
        let (mut delivery, prompted) = pending.machine.close(registry);
        delivery.conversation_id = pending.identity.conversation_id;
        self.refused = Refused {
            member: pending.member,
            delivery,
            queue: pending.queue,
            prompted,
            observer,
        };
    }

    pub(super) fn observer(&mut self) -> Option<Box<observe::Run>> {
        self.refused.observer.take()
    }

    /// When the run began, its hooks, and whether it had loaded its skills.
    pub(super) fn observed(&self) -> (&Stamp, Vec<Vec<Record>>, bool) {
        (
            &self.start,
            self.refused.delivery.handled.clone(),
            self.refused.prompted,
        )
    }

    pub(super) fn identity(&self) -> (&str, &str) {
        (&self.run_id, &self.refused.delivery.conversation_id)
    }

    pub(super) fn said(
        &mut self,
        event: crate::run_engine::lifecycle_hooks::Event,
        output: crate::run_engine::lifecycle_hooks::Resolution,
    ) {
        self.refused.delivery.append(event, output);
    }

    pub(super) fn trace(&self) -> &str {
        &self.trace_id
    }

    /// The observer decides which trace the run belongs to.
    pub(super) fn follow(&mut self, trace_id: &str) {
        trace_id.clone_into(&mut self.trace_id);
    }

    pub(super) fn warnings(&self) -> Vec<Warning> {
        let hooks = self.refused.delivery.handled.iter().flatten();
        hooks.filter_map(Warning::of).collect()
    }

    /// The consumer still gets what the hooks said.
    pub(super) fn publish(&self) -> Result<Events, WireFault> {
        let Some(queue) = &self.refused.queue else {
            return Ok(Events::default());
        };
        let delivery = &self.refused.delivery;
        let events: Vec<_> = delivery
            .system_messages
            .iter()
            .map(|(event, message)| {
                crate::run_engine::Event::notice(
                    (&self.run_id, &delivery.conversation_id),
                    self.refused.member.as_ref(),
                    (event.name(), message.clone()),
                    (None, None),
                )
            })
            .collect();
        if self.typed {
            return Ok(crate::run_engine::session_stream::typed::admission(
                &events,
                true,
                self.hook_message_events,
            ));
        }
        queue.publish_batch(&events, (true, self.surface.batch_mode()), None)
    }

    pub(super) fn report<T>(
        &self,
        (status, code): (Status, &str),
        delivery: Delivery,
        project: impl FnOnce(RunReport<'_>) -> T,
    ) -> T {
        let evidence = Usage::default().finish();
        let usage = UsageReport::new(&evidence, &[]);
        let mut hooks = OperationTally::default();
        let mut failures = Ledger::default();
        for hook in self.refused.delivery.handled.iter().flatten() {
            hooks.record(hook.ended.status);
            if hook.ended.status != Status::Success {
                failures.fail(None);
            }
        }
        let errors = usage_diagnostics((&[], failures.failures()), &usage, &Reason::Aborted, &[Some(code)]);
        project(RunReport {
            kind: "run-terminal-record",
            run_id: &self.run_id,
            trace_id: &self.trace_id,
            started_at: &self.start.at,
            ended_at: &self.end.at,
            duration_ms: (self.end.monotonic_ms - self.start.monotonic_ms).max(0.0),
            status,
            usage,
            model_calls: &[],
            tool_source_snapshots: &[],
            operation_counts: OperationCounts::before_turn(hooks, self.refused.prompted),
            errors,
            delivery,
        })
    }
}

impl Host {
    /// The run does not start. Keep what its hooks did for the report.
    pub(super) fn close_admission(&mut self, pending: Pending) {
        if let Some(clock) = self.admission.as_mut() {
            clock.close(pending, &self.registry);
        }
    }
}

impl JsonSession {
    // Keep the original abort until the stop callback for the interrupted start has returned.
    pub(in crate::run_engine::session) fn abort_member<T>(
        &mut self,
        input: crate::run_engine::session::AbortStep,
        emit: impl FnOnce(publication::Publication<'_>) -> Result<T, WireFault>,
    ) -> Result<T, WireFault> {
        use crate::run_engine::lifecycle_hooks::{Event, session::Intent};
        let Some(pending) = self.lifecycle_pending.as_ref().filter(|p| p.machine.starting_worker()) else {
            return self.abort_lifecycle(input, emit);
        };
        let host = self.lifecycle.as_mut().ok_or(WireFault::Run(Fault::CompletionOrder))?;
        let worker = host.worker.clone().ok_or(WireFault::Run(Fault::CompletionOrder))?;
        let Some(wave) = host.registry.wave(Event::SubagentStop, Some(&worker.agent_type)) else {
            return self.abort_lifecycle(input, emit);
        };
        let clock = host.admission.as_mut().ok_or(WireFault::Run(Fault::CompletionOrder))?;
        if clock.cleanup.is_some() {
            return self.abort_lifecycle(input, emit);
        }
        let id = super::EffectId(self.next_effect);
        self.next_effect = self
            .next_effect
            .checked_add(1)
            .ok_or(WireFault::Run(Fault::IdExhausted))?;
        clock.cleanup = Some((id, Box::new(input)));
        let (run, conversation) = pending.callback_identity();
        let effect = super::Effect::LifecycleAdmission {
            agent_id: Some(worker.agent_id.clone()),
            agent_type: Some(worker.agent_type.clone()),
            id,
            request: Box::new(super::Request::for_intent(
                wave,
                Intent::SubagentStop {
                    worker,
                    last_assistant_message: String::new(),
                    stop_hook_active: false,
                },
            )),
            run_id: run.into(),
            conversation_id: conversation.into(),
            turn: None,
            step: None,
        };
        emit(publication::Publication::worker_cleanup(&effect))
    }

    pub(in crate::run_engine::session) fn resume_member<T>(
        &mut self,
        input: super::Resume,
        emit: impl FnOnce(publication::Publication<'_>) -> Result<T, WireFault>,
    ) -> Result<T, WireFault> {
        let cleanup = self
            .lifecycle
            .as_mut()
            .and_then(|h| h.admission.as_mut())
            .and_then(|c| c.cleanup.take());
        let Some((expected, abort)) = cleanup else {
            return self.resume_lifecycle(input, emit);
        };
        if !matches!(input.replies.as_slice(), [super::Completion::LifecycleAdmission { id, .. }] if *id == expected) {
            return Err(WireFault::Run(Fault::CompletionOrder));
        }
        self.abort_lifecycle(*abort, emit)
    }

    pub(super) fn refuse_skills<T>(
        &mut self,
        (id, error): (super::EffectId, u32),
        stamp: Stamp,
        emit: impl FnOnce(publication::Publication<'_>) -> Result<T, WireFault>,
    ) -> Result<T, WireFault> {
        if self.lifecycle_pending.as_ref().and_then(|pending| pending.effect) != Some(id) {
            return Err(WireFault::Run(Fault::CompletionOrder));
        }
        let mut host = self.lifecycle.take().ok_or(WireFault::Run(Fault::CompletionOrder))?;
        let pending = self
            .lifecycle_pending
            .take()
            .ok_or(WireFault::Run(Fault::CompletionOrder))?;
        if let Some(clock) = host.admission.as_mut() {
            clock.end = stamp;
        }
        host.close_admission(*pending);
        self.publish_rejection(host, Refusal::Skills(error), emit)
    }

    pub(super) fn publish_rejection<T>(
        &mut self,
        mut host: Box<Host>,
        refusal: Refusal,
        emit: impl FnOnce(publication::Publication<'_>) -> Result<T, WireFault>,
    ) -> Result<T, WireFault> {
        let refusal = match host.leave(refusal, super::EffectId(self.next_effect)) {
            Leave::Reject(refusal) => refusal,
            Leave::Tell(effect) => {
                self.lifecycle = Some(host);
                self.next_effect = self
                    .next_effect
                    .checked_add(1)
                    .ok_or(WireFault::Run(Fault::IdExhausted))?;
                return emit(publication::Publication::worker_cleanup(&effect));
            }
        };
        let clock = host.admission.take();
        let mut clock = clock.ok_or(WireFault::Run(Fault::CompletionOrder))?;
        // The next run adds what the hooks of this one had to say.
        host.inbox
            .context
            .append(&mut clock.refused.delivery.additional_context);
        self.lifecycle = Some(host);
        let aborted = matches!(refusal, Refusal::Aborted(_));
        let mut error = None;
        let (code, message) = match refusal {
            Refusal::Skills(index) => {
                error = Some(index);
                ("OPERATION_FAILED".into(), String::new())
            }
            Refusal::Stopped(message) => (ModelFailure::HOOK_STOP.into(), message),
            Refusal::RouteDenied(message) => (ModelFailure::SWITCH_DENIED.into(), message),
            Refusal::Aborted(code) => (code.unwrap_or_else(|| "OPERATION_FAILED".into()), String::new()),
        };
        let status = if aborted { Status::Aborted } else { Status::Error };
        let rejected = Rejected {
            error,
            clock,
            status,
            code,
            message,
        };
        self.reject(rejected, emit)
    }
}

pub(super) fn admission_fault(error: AdmissionFault) -> WireFault {
    use AdmissionFault::{Lifecycle, PromptBlocked, ReceiptOrder, Registry};
    match error {
        Registry(_) | ReceiptOrder => WireFault::Run(Fault::CompletionOrder),
        Lifecycle(error) => wire_fault(error),
        PromptBlocked(message) => WireFault::Run(Fault::LifecycleStopped { message }),
    }
}

fn wire_fault(error: crate::run_engine::lifecycle_hooks::session::Fault) -> WireFault {
    use crate::run_engine::lifecycle_hooks::session::Fault as State;
    let fault = match error {
        State::Order => Fault::CompletionOrder,
        State::Stopped(message) => Fault::LifecycleStopped { message },
        State::RouteDenied(message) => Fault::LifecycleRouteDenied { message },
    };
    WireFault::Run(fault)
}
