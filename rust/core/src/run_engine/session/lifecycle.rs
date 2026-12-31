//! Suspend session admission while one captured lifecycle callback wave is active.
mod bindings;
pub(super) use bindings::{Bindings, instruction_id};
mod end;
mod farewell;
mod idle;
mod rejection;
mod start;
mod unheard;

use super::{JsonSession, Resume, RunEvents, Start, WireFault, input::Input, publication};
use crate::{
    model::Message,
    run_engine::{
        Completion, Effect, EffectId, Event, Fault,
        lifecycle_hooks::{
            admission::{Admission, Delivery, Fault as AdmissionFault, Request},
            dispatch::{Hook, Registry, Reply},
            prompts::{Inspections, StoredPrompt},
            session::{Route, Session, Source},
        },
    },
};
use serde::{Deserialize, Serialize};

pub(super) struct Host {
    pub(super) worker: Option<crate::run_engine::lifecycle_hooks::session::Worker>,
    /// A port has received this failed admission. Its generation still owns
    /// the worker slot until the host acknowledges the rejected run.
    pub(super) refused_member: Option<Box<super::managed_members::WorkerTerminal>>,
    activations: crate::run_engine::lifecycle_hooks::skills::Activations,
    state: Session,
    pub(super) registry: std::sync::Arc<Registry>,
    pub(super) inspected: Inspections,
    pub(super) stored_input: bool,
    /// The turn and the step that began last in the last run.
    begun: Option<(u32, u32)>,
    once: bool,
    ending: Option<(EffectId, crate::run_engine::lifecycle_hooks::dispatch::Wave)>,
    terminated: bool,
    admission: Option<rejection::AdmissionClock>,
    farewell: Option<Box<farewell::Farewell>>,
    unheard: Option<Box<unheard::Unheard>>,
    inbox: crate::run_engine::lifecycle_hooks::work::Inbox,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Identity {
    #[serde(skip_serializing)]
    background: Option<crate::run_engine::lifecycle_hooks::dispatch::Background>,
    #[serde(skip_serializing)]
    worker: Option<crate::run_engine::lifecycle_hooks::session::Worker>,
    conversation_id: String,
    instructions: Option<String>,
    #[serde(default)]
    overlay: bool,
    /// The session closes behind this run.
    #[serde(default, skip_serializing)]
    once: bool,
}

pub(super) struct Pending {
    machine: Admission,
    start: Start,
    queue: Option<RunEvents>,
    identity: Identity,
    effect: Option<EffectId>,
}

pub(super) enum Publication {
    Call { id: EffectId, request: Box<Request> },
    Ready(Box<Ready>),
}

pub(super) struct Ready {
    pub(super) start: Start,
    pub(super) queue: Option<RunEvents>,
    pub(super) delivery: Delivery,
    pub(super) input: Option<Message>,
}

impl Host {
    pub(super) fn capture(config: Vec<Hook>, restored: bool) -> Result<Option<Box<Self>>, WireFault> {
        if config.is_empty() {
            return Ok(None);
        }
        let registry = Registry::capture(config).map_err(|_| WireFault::Run(Fault::InvalidConfig))?;
        let source = if restored { Source::resumed() } else { Source::default() };
        Ok(Some(Box::new(Self {
            worker: None,
            refused_member: None,
            state: Session::new(source),
            activations: Default::default(),
            registry: std::sync::Arc::new(registry),
            inspected: Inspections::default(),
            stored_input: false,
            begun: None,
            once: false,
            ending: None,
            terminated: false,
            admission: None,
            farewell: None,
            unheard: None,
            inbox: crate::run_engine::lifecycle_hooks::work::Inbox::default(),
        })))
    }

    pub(super) fn prepare(
        &mut self,
        (mut start, queue): (Start, Option<RunEvents>),
        (route, initial, message): (Route, Route, Option<Message>),
    ) -> Result<Pending, WireFault> {
        let mut identity = start.lifecycle.take().ok_or(WireFault::Run(Fault::InvalidConfig))?;
        self.admission = Some(rejection::AdmissionClock::open(&start));
        self.begun = None;
        self.once = identity.once;
        self.state.prime_route(initial);
        let mut preparation = self
            .state
            .prepare(route, (identity.instructions.clone(), identity.overlay));
        if let Some(worker) = identity.worker.take() {
            self.worker = Some(worker);
        }
        if let Some(worker) = self.worker.clone() {
            self.registry.identify(&worker);
            preparation.worker(worker);
        }
        let machine = Admission::new(preparation, message);
        if let Some(batch) = identity.background.take() {
            self.inbox.hold(batch, (None, None));
        }
        Ok(Pending {
            machine,
            start,
            queue,
            identity,
            effect: None,
        })
    }

    pub(super) fn next(
        &mut self,
        mut pending: Pending,
        (effect, history): (EffectId, &[std::sync::Arc<Message>]),
    ) -> Result<(Publication, Option<Box<Pending>>), WireFault> {
        if pending.effect.is_some() {
            return Err(WireFault::Run(Fault::CompletionOrder));
        }
        if let Some(request) = pending
            .machine
            .next(
                &mut self.state,
                &self.registry,
                (effect, || self.inspected.pending(history)),
            )
            .map_err(admission_fault)?
        {
            pending.effect = Some(effect);
            return Ok((
                Publication::Call {
                    id: effect,
                    request: Box::new(request),
                },
                Some(Box::new(pending)),
            ));
        }
        let (input, mut delivery) = pending.machine.finish();
        delivery.conversation_id = pending.identity.conversation_id;
        Ok((
            Publication::Ready(Box::new(Ready {
                start: pending.start,
                queue: pending.queue,
                delivery,
                input,
            })),
            None,
        ))
    }

    pub(super) fn settle(&mut self, pending: &mut Pending, (id, reply): (EffectId, Reply)) -> Result<(), WireFault> {
        if pending.effect != Some(id) {
            return Err(WireFault::Run(Fault::CompletionOrder));
        }
        pending.effect = None;
        pending
            .machine
            .settle(&mut self.state, &self.registry, (id, reply))
            .map_err(admission_fault)
    }

    pub(super) fn mark_submitted(&mut self, message: &Message) {
        if crate::run_engine::history_log::human_input(message) {
            self.inspected.check_submitted(message);
        }
    }

    pub(super) fn mark_stored(&mut self, prompt: &StoredPrompt) {
        self.inspected.checked(prompt);
    }
}

use rejection::admission_fault;

impl JsonSession {
    pub(super) fn begin_lifecycle<T>(
        &mut self,
        mut start: Start,
        queue: Option<RunEvents>,
        emit: impl FnOnce(publication::Publication<'_>) -> Result<T, WireFault>,
    ) -> Result<T, WireFault> {
        if start.source_failed {
            return self.start_admitted(start, queue, emit);
        }
        self.check_admission()?;
        // The hooks still hear that a session starts whose input is refused.
        let admitted = start.admit_message(self.log.next_entry());
        self.commit_waiting()?;
        let input = if admitted { start.input.take() } else { None };
        let message = input
            .map(|value| value.into_message(&start.run_id, self.log.next_entry()))
            .transpose()
            .map_err(WireFault::Run)?;
        let route = start.route.as_ref().map_or_else(
            || Route {
                provider: self.config.provider.clone(),
                model: self.config.model.clone(),
            },
            |requested| Route {
                provider: requested.provider.clone(),
                model: requested.model.clone(),
            },
        );
        let cut_off = start.aborted.take();
        let mut host = self.lifecycle.take().ok_or(WireFault::Run(Fault::InvalidConfig))?;
        host.stored_input = !self.history.is_empty()
            && host
                .registry
                .has(crate::run_engine::lifecycle_hooks::Event::UserPromptSubmit);
        let initial = Route {
            provider: self.config.provider.clone(),
            model: self.config.model.clone(),
        };
        let result = host.prepare(
            (start, queue),
            (route, initial, message.map(std::sync::Arc::unwrap_or_clone)),
        );
        // No hook hears of a run that its caller had cut off before.
        if let (Some(cut_off), Ok(_)) = (&cut_off, &result) {
            host.close_admission(result?);
            return self.publish_rejection(host, rejection::Refusal::Aborted(cut_off.code.clone()), emit);
        }
        self.lifecycle_next(host, result, emit)
    }

    pub(super) fn resume_lifecycle<T>(
        &mut self,
        receipt: Resume,
        emit: impl FnOnce(publication::Publication<'_>) -> Result<T, WireFault>,
    ) -> Result<T, WireFault> {
        if let Some(farewell) = self.take_farewell() {
            return self.finish_farewell(*farewell, Some(receipt), emit);
        }
        if receipt.observation.is_some()
            || receipt.estimated_usage.is_some()
            || receipt.provider_sequence.is_some()
            || receipt.model_report.is_some()
            || receipt.model_timing.is_some()
        {
            return Err(WireFault::Run(Fault::CompletionKind));
        }
        if let [
            Completion::Failure {
                id,
                error,
                skills: true,
                ..
            },
        ] = receipt.replies.as_slice()
        {
            return self.refuse_skills((*id, *error), receipt.stamp, emit);
        }
        let [Completion::LifecycleAdmission { id, reply }] =
            <[_; 1]>::try_from(receipt.replies).map_err(|_| WireFault::Run(Fault::CompletionCount))?
        else {
            return Err(WireFault::Run(Fault::CompletionKind));
        };
        let mut host = self.lifecycle.take().ok_or(WireFault::Run(Fault::InvalidConfig))?;
        if let Some(clock) = host.admission.as_mut() {
            clock.end = receipt.stamp.clone();
        }
        let result = self
            .lifecycle_pending
            .take()
            .ok_or(WireFault::Run(Fault::CompletionOrder))
            .and_then(|mut pending| {
                if let Some(batch) = receipt.background {
                    host.inbox.hold(batch, (None, None));
                }
                if let Err(fault) = host.settle(&mut pending, (id, reply)) {
                    host.close_admission(*pending);
                    return Err(fault);
                }
                for prompt in pending.machine.take_stored() {
                    self.accept_stored_lifecycle_prompt(&mut host, prompt, (&pending.start.run_id, &receipt.stamp.at))?;
                }
                Ok(*pending)
            });
        self.lifecycle_next(host, result, emit)
    }

    pub(super) fn abort_lifecycle<T>(
        &mut self,
        receipt: super::AbortStep,
        emit: impl FnOnce(publication::Publication<'_>) -> Result<T, WireFault>,
    ) -> Result<T, WireFault> {
        if let Some(farewell) = self.take_farewell() {
            return self.finish_farewell(*farewell, None, emit);
        }
        let mut pending = self
            .lifecycle_pending
            .take()
            .ok_or(WireFault::Run(Fault::CompletionOrder))?;
        if !receipt.sealed {
            let mut host = self.lifecycle.take().ok_or(WireFault::Run(Fault::CompletionOrder))?;
            if let Some(clock) = host.admission.as_mut() {
                clock.end = receipt.stamp;
            }
            host.close_admission(*pending);
            return self.publish_rejection(host, rejection::Refusal::Aborted(receipt.code), emit);
        }
        // A runtime that closes settles the run like one that had started.
        pending.start.input = None;
        pending.start.admit_sources().map_err(WireFault::Run)?;
        pending.start.prepare_tool_sources = false;
        pending.start.memory_binding = None;
        let (opened, _) = self.start_run_step(pending.start, pending.queue)?;
        let (mut step, stamp) = self.abort_run_step(receipt)?;
        step.events.splice(
            ..0,
            opened
                .events
                .into_iter()
                .filter(|event| matches!(event, Event::TurnStart { .. })),
        );
        self.observed_publish(
            step,
            (stamp, true, crate::run_engine::event_queue::Delivery::default()),
            emit,
        )
    }

    fn lifecycle_next<T>(
        &mut self,
        mut host: Box<Host>,
        pending: Result<Pending, WireFault>,
        emit: impl FnOnce(publication::Publication<'_>) -> Result<T, WireFault>,
    ) -> Result<T, WireFault> {
        let result = pending.and_then(|pending| host.next(pending, (EffectId(self.next_effect), &self.history)));
        match result {
            Ok((Publication::Call { id, request }, Some(mut pending))) => {
                let (run_id, conversation_id) = pending.callback_identity();
                let effect = Effect::LifecycleAdmission {
                    agent_id: host.worker.as_ref().map(|w| w.agent_id.clone()),
                    agent_type: host.worker.as_ref().map(|w| w.agent_type.clone()),
                    id,
                    request,
                    run_id: run_id.into(),
                    conversation_id: conversation_id.into(),
                    turn: None,
                    step: None,
                };
                self.next_effect = self
                    .next_effect
                    .checked_add(1)
                    .ok_or(WireFault::Run(Fault::IdExhausted))?;
                self.lifecycle = Some(host);
                let events = pending.messages()?;
                self.lifecycle_pending = Some(pending);
                emit(publication::Publication::between_hooks(&effect, events))
            }
            Ok((Publication::Ready(ready), None)) => self.finish_lifecycle_start(host, *ready, emit),
            Err(WireFault::Run(Fault::LifecycleStopped { message })) => {
                self.publish_rejection(host, rejection::Refusal::Stopped(message), emit)
            }
            Err(WireFault::Run(Fault::LifecycleRouteDenied { message })) => {
                self.publish_rejection(host, rejection::Refusal::RouteDenied(message), emit)
            }
            Err(error) => {
                self.lifecycle = Some(host);
                Err(error)
            }
            _ => {
                self.lifecycle = Some(host);
                Err(WireFault::Run(Fault::CompletionOrder))
            }
        }
    }
}
