//! Resolve the lifecycle stop gate before a completed answer becomes terminal.
use super::{
    Decision, Event as HookEvent, Resolution,
    admission::{Delivery, Request},
    dispatch::{Reply, Wave},
    work::accept_delivery,
};
use crate::{
    model::{ContentBlock, ExtraFields},
    run_engine::{AgentRun, Effect, Event, Fault, HistoryEvent, ModelFailure, Phase, Reason, Step},
};
use serde_json::{Value, json};

const CONTINUATION_LIMIT: u8 = 8;

#[derive(Clone, Copy)]
pub(in crate::run_engine) enum Consumer {
    BeforeTurnEnd,
    Final { yielded: bool },
}

pub(in crate::run_engine) struct Pending {
    consumer: Consumer,
    wave: Wave,
    reason: Reason,
    decision: StopDecision,
}

#[derive(Default)]
struct StopDecision {
    blocked: Option<(HookEvent, String)>,
    stop: Option<String>,
}

impl AgentRun {
    pub(in crate::run_engine) fn lifecycle_stop(
        &mut self,
        step: &mut Step,
        reason: Reason,
        consumer: Consumer,
    ) -> Result<(), Fault> {
        let wave = self.lifecycle.as_ref().and_then(|run| {
            matches!(reason, Reason::Completed)
                .then(|| run.registry.wave(HookEvent::Stop, None))
                .flatten()
        });
        let Some(wave) = wave else {
            return self.worker_gate(step, (reason, consumer), StopDecision::default());
        };
        let run = self.lifecycle.as_ref().ok_or(Fault::CompletionOrder)?;
        let request = Request::for_stop(
            wave.clone(),
            reason.clone(),
            self.text.to_string(),
            run.stop_continuations != 0,
        );
        self.issue_stop(
            step,
            request,
            Pending {
                consumer,
                wave,
                reason,
                decision: StopDecision::default(),
            },
        )
    }

    fn issue_stop(&mut self, step: &mut Step, request: Request, pending: Pending) -> Result<(), Fault> {
        let id = self.next_id()?;
        let run = self.lifecycle.as_ref().ok_or(Fault::CompletionOrder)?;
        step.effects.push(Effect::LifecycleAdmission {
            id,
            request: Box::new(request),
            agent_id: run.worker.as_ref().map(|w| w.agent_id.clone()),
            agent_type: run.worker.as_ref().map(|w| w.agent_type.clone()),
            run_id: run.run_id.clone(),
            conversation_id: run.conversation_id.clone(),
            turn: Some(self.config.turn),
            step: Some(self.steps),
        });
        self.phase = Phase::LifecycleStop(Box::new(pending));
        Ok(())
    }

    // Both callbacks see the same continuation count. A Stop block takes
    // precedence, but the worker callback still runs before the decision.
    fn worker_gate(
        &mut self,
        step: &mut Step,
        (reason, consumer): (Reason, Consumer),
        decision: StopDecision,
    ) -> Result<(), Fault> {
        if matches!(consumer, Consumer::BeforeTurnEnd)
            && let Some(run) = self.lifecycle.as_mut()
            && let Some(worker) = run.worker.as_ref()
            && let Some(wave) = run.registry.wave(HookEvent::SubagentStop, Some(&worker.agent_type))
        {
            run.worker_stop_step = Some(self.steps);
            let intent = super::session::Intent::SubagentStop {
                worker: worker.clone(),
                last_assistant_message: self.text.to_string(),
                stop_hook_active: run.stop_continuations != 0,
            };
            return self.issue_stop(
                step,
                Request::for_intent(wave.clone(), intent),
                Pending {
                    consumer,
                    wave,
                    reason,
                    decision,
                },
            );
        }
        self.finish_stop(step, (reason, consumer), decision)
    }

    pub(in crate::run_engine) fn lifecycle_stop_receipt(&mut self, step: &mut Step, reply: Reply) -> Result<(), Fault> {
        let Phase::LifecycleStop(pending) = std::mem::replace(&mut self.phase, Phase::Ready) else {
            return Err(Fault::CompletionKind);
        };
        let Pending {
            consumer,
            reason,
            wave,
            decision: StopDecision { blocked, stop },
        } = *pending;
        let event = wave.event;
        let run = self.lifecycle.as_ref().ok_or(Fault::CompletionOrder)?;
        let (mut output, _) = run.registry.settle(wave, reply).map_err(|_| Fault::CompletionKind)?;
        let stop = stop.or_else(|| output.stop.take());
        let blocked = blocked.or_else(|| match (output.decision.take(), consumer) {
            (Some((Decision::Block, message)), Consumer::BeforeTurnEnd)
                if run.stop_continuations < CONTINUATION_LIMIT =>
            {
                Some((
                    event,
                    message.unwrap_or_else(|| "A lifecycle hook requested more work.".into()),
                ))
            }
            _ => None,
        });
        let run_id = run.run_id.clone();
        let delivery = stop_delivery(event, output, &run.conversation_id);
        let position = (Some(self.config.turn), Some(self.steps));
        step.events.extend(accept_delivery(self, delivery, &run_id, position));
        if event == HookEvent::Stop {
            self.worker_gate(step, (reason, consumer), StopDecision { blocked, stop })
        } else {
            self.finish_stop(step, (reason, consumer), StopDecision { blocked, stop })
        }
    }

    fn finish_stop(
        &mut self,
        step: &mut Step,
        (reason, consumer): (Reason, Consumer),
        StopDecision { blocked, stop }: StopDecision,
    ) -> Result<(), Fault> {
        if let Some(message) = stop {
            self.finish(
                step,
                Reason::Error {
                    failure: ModelFailure::local("LIFECYCLE_HOOK_STOP", message),
                },
            );
            return Ok(());
        }
        if let Some(blocked) = blocked {
            let run = self.lifecycle.as_ref().ok_or(Fault::CompletionOrder)?;
            return self.continue_after_lifecycle_stop(
                step,
                blocked,
                (run.run_id.clone(), run.conversation_id.clone()),
            );
        }
        self.after_lifecycle_stop(step, reason, consumer)
    }

    fn continue_after_lifecycle_stop(
        &mut self,
        step: &mut Step,
        (event, reason): (HookEvent, String),
        (run_id, conversation_id): (String, String),
    ) -> Result<(), Fault> {
        let run = self.lifecycle.as_mut().ok_or(Fault::CompletionOrder)?;
        run.stop_continuations = run.stop_continuations.checked_add(1).ok_or(Fault::IdExhausted)?;
        if self.config.emit_events {
            step.events.push(Event::HookSystemMessage {
                run_id,
                conversation_id,
                hook_event_name: event.name(),
                message: reason.clone(),
                turn: Some(self.config.turn),
                step: Some(self.steps),
            });
        }
        let content = ContentBlock {
            kind: "text".into(),
            fields: ExtraFields::from_iter([("text".into(), Value::String(reason))]),
        };
        let message = self.message(
            "user",
            vec![content],
            json!({"kind": "app", "producer": "lifecycle-hooks"}),
        );
        step.history.push(HistoryEvent::User {
            message: message.clone(),
        });
        self.history.push(message);
        self.next_model(step)
    }

    fn after_lifecycle_stop(&mut self, step: &mut Step, reason: Reason, consumer: Consumer) -> Result<(), Fault> {
        match consumer {
            Consumer::BeforeTurnEnd => self.end_turn(step, reason, true),
            Consumer::Final { yielded } => {
                self.finish_deep_or_terminal(step, reason, false)?;
                if yielded && let Some(done) = &mut step.done {
                    done.yielded = Some(true);
                }
                Ok(())
            }
        }
    }
}

fn stop_delivery(event: HookEvent, result: Resolution, conversation_id: &str) -> Delivery {
    let mut delivery = Delivery::default();
    delivery.conversation_id = conversation_id.into();
    delivery.append(event, result);
    delivery
}
