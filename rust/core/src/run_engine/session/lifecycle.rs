//! Suspend session admission while one captured lifecycle callback wave is active.
mod end;
mod rejection;

use super::{JsonSession, RunEvents, Start, WireFault};
use crate::{
    model::Message,
    run_engine::{
        EffectId, Fault,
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
    state: Session,
    pub(super) registry: std::sync::Arc<Registry>,
    inspected: Inspections,
    ending: Option<(EffectId, crate::run_engine::lifecycle_hooks::dispatch::Wave)>,
    terminated: bool,
    admission: Option<rejection::AdmissionClock>,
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
            state: Session::new(source),
            registry: std::sync::Arc::new(registry),
            inspected: Inspections::default(),
            ending: None,
            terminated: false,
            admission: None,
        })))
    }

    pub(super) fn prepare(
        &mut self,
        (mut start, queue): (Start, Option<RunEvents>),
        (route, initial, message): (Route, Route, Option<Message>),
    ) -> Result<Pending, WireFault> {
        let mut identity = start.lifecycle.take().ok_or(WireFault::Run(Fault::InvalidConfig))?;
        self.admission = Some(rejection::AdmissionClock::open(&start));
        self.state.prime_route(initial);
        let mut preparation = self
            .state
            .prepare(route, (identity.instructions.clone(), identity.overlay));
        if let Some(worker) = identity.worker.take() {
            self.worker = Some(worker);
        }
        if let Some(worker) = self.worker.clone() {
            preparation.worker(worker);
        }
        let mut machine = Admission::new(preparation, message);
        if let Some(batch) = identity.background.take() {
            machine.background(&self.registry, batch).map_err(admission_fault)?;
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

    pub(super) fn start_work(&mut self, identity: (&str, &str)) -> Box<crate::run_engine::lifecycle_hooks::work::Run> {
        let mut work = Box::new(crate::run_engine::lifecycle_hooks::work::Run::new(
            std::sync::Arc::clone(&self.registry),
            std::mem::take(&mut self.inspected),
            identity,
        ));
        work.worker.clone_from(&self.worker);
        work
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

impl Pending {
    pub(super) fn callback_identity(&self) -> (&str, &str) {
        (&self.start.run_id, &self.identity.conversation_id)
    }
}

use rejection::admission_fault;

impl JsonSession {
    pub(super) fn retain_lifecycle_work(&mut self, run: Option<Box<crate::run_engine::lifecycle_hooks::work::Run>>) {
        if let Some((host, run)) = self.lifecycle.as_mut().zip(run) {
            host.inspected = run.inspected;
        }
    }

    pub(super) fn check_lifecycle_idle(&self) -> Result<(), WireFault> {
        if self.lifecycle_pending.is_some() {
            return Err(WireFault::Run(Fault::AlreadyStarted));
        }
        if self.lifecycle.as_ref().is_some_and(|host| host.terminated) {
            return Err(WireFault::Run(Fault::Finished));
        }
        Ok(())
    }
}

use super::{Resume, input::Input, publication};
use crate::run_engine::{Completion, Effect, Event};

impl JsonSession {
    pub(super) fn begin_lifecycle<T>(
        &mut self,
        mut start: Start,
        queue: Option<RunEvents>,
        emit: impl FnOnce(publication::Publication<'_>) -> Result<T, WireFault>,
    ) -> Result<T, WireFault> {
        self.check_admission()?;
        if !start.admit_message() {
            return self.start_admitted(start, queue, emit);
        }
        self.commit_waiting()?;
        let message = start
            .input
            .take()
            .map(|value| value.into_message(&start.run_id))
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
        let mut host = self.lifecycle.take().ok_or(WireFault::Run(Fault::InvalidConfig))?;
        let initial = Route {
            provider: self.config.provider.clone(),
            model: self.config.model.clone(),
        };
        let result = host.prepare(
            (start, queue),
            (route, initial, message.map(std::sync::Arc::unwrap_or_clone)),
        );
        self.lifecycle_next(host, result, emit)
    }

    pub(super) fn resume_lifecycle<T>(
        &mut self,
        receipt: Resume,
        emit: impl FnOnce(publication::Publication<'_>) -> Result<T, WireFault>,
    ) -> Result<T, WireFault> {
        if receipt.observation.is_some()
            || receipt.estimated_usage.is_some()
            || receipt.provider_sequence.is_some()
            || receipt.model_report.is_some()
            || receipt.model_timing.is_some()
        {
            return Err(WireFault::Run(Fault::CompletionKind));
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
                host.settle(&mut pending, (id, reply))?;
                if let Some(batch) = receipt.background {
                    pending
                        .machine
                        .background(&host.registry, batch)
                        .map_err(admission_fault)?;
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
        let mut pending = self
            .lifecycle_pending
            .take()
            .ok_or(WireFault::Run(Fault::CompletionOrder))?;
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
            Ok((Publication::Call { id, request }, Some(pending))) => {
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
                self.lifecycle_pending = Some(pending);
                emit(publication::Publication::admission(std::slice::from_ref(&effect)))
            }
            Ok((Publication::Ready(ready), None)) => self.finish_lifecycle_start(host, *ready, emit),
            Err(WireFault::Run(Fault::LifecycleStopped { message })) => {
                self.publish_rejection(host, ("LIFECYCLE_HOOK_STOP", message), emit)
            }
            Err(WireFault::Run(Fault::LifecycleRouteDenied { message })) => {
                self.publish_rejection(host, ("LIFECYCLE_MODEL_SWITCH_DENIED", message), emit)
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

    fn finish_lifecycle_start<T>(
        &mut self,
        mut host: Box<Host>,
        ready: Ready,
        emit: impl FnOnce(publication::Publication<'_>) -> Result<T, WireFault>,
    ) -> Result<T, WireFault> {
        host.admission = None;
        let Ready {
            mut start,
            queue,
            delivery,
            input,
        } = ready;
        let message = input.map(|message| {
            if delivery.rewritten {
                crate::run_engine::lifecycle_hooks::prompts::rewritten_prompt(
                    message.into(),
                    crate::run_engine::trace::message_id(b"agent-sdk lifecycle input\0", start.run_id.as_bytes(), 0),
                )
            } else {
                message.into()
            }
        });
        if let Some(message) = &message {
            host.mark_submitted(message);
        }
        self.lifecycle = Some(host);
        start.input = message.map(Input::Captured);
        start.lifecycle_delivery = Some(delivery);
        self.start_admitted(start, queue, emit)
    }
}
