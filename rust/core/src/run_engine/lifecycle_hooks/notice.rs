//! Preserve the exact pending operations while a lifecycle notification is in flight.
use super::{
    Event,
    admission::{Delivery, Request},
    dispatch::{Reply, Wave},
};
use crate::run_engine::{AgentRun, Effect, Fault, Outcome, Phase, Reason, Step};

pub(super) struct Notice {
    wave: Wave,
    request: Request,
}

pub(in crate::run_engine) struct Pending {
    wave: Wave,
    phase: Phase,
    effects: Vec<Effect>,
    done: Option<Outcome>,
}

impl AgentRun {
    pub(in crate::run_engine) fn queue_notice(&mut self, kind: &'static str, message: impl FnOnce() -> String) {
        let Some(run) = self.lifecycle.as_mut() else { return };
        if let Some(wave) = run.registry.wave(Event::Notification, Some(kind)) {
            run.notices.push_back(Notice {
                request: Request::notification(wave.clone(), kind, message()),
                wave,
            });
        }
    }

    pub(in crate::run_engine) fn notify_terminal(&mut self, reason: &Reason) {
        let Some(run) = self.lifecycle.as_mut() else { return };
        if run.worker_stop_step != Some(self.steps)
            && let Some(worker) = run.worker.clone()
            && let Some(wave) = run.registry.wave(Event::SubagentStop, Some(&worker.agent_type))
        {
            let intent = super::session::Intent::SubagentStop {
                worker,
                last_assistant_message: self.text.to_string(),
                stop_hook_active: run.stop_continuations != 0,
            };
            run.notices.push_back(Notice {
                request: Request::for_intent(wave.clone(), intent),
                wave,
            });
        }
        match reason {
            Reason::Error { failure } if failure.code != "LIFECYCLE_HOOK_STOP" => {
                if let Some(wave) = run.registry.wave(Event::StopFailure, Some(&failure.code)) {
                    run.notices.push_back(Notice {
                        request: Request::failure(wave.clone(), reason.clone()),
                        wave,
                    });
                }
            }
            Reason::BudgetExhausted { budget, .. } => {
                self.queue_notice("budget-warning", || format!("Run budget exhausted: {}", budget.label()))
            }
            _ => {}
        }
    }

    pub(in crate::run_engine) fn publish_with_notices(&mut self, mut step: Step) -> Result<Step, Fault> {
        if let Some(notice) = self.lifecycle.as_mut().and_then(|run| run.notices.pop_front()) {
            let id = self.next_id()?;
            let run = self.lifecycle.as_ref().ok_or(Fault::CompletionOrder)?;
            self.phase = Phase::Notifying(Box::new(Pending {
                phase: std::mem::replace(&mut self.phase, Phase::Ready),
                wave: notice.wave,
                effects: std::mem::take(&mut step.effects),
                done: step.done.take(),
            }));
            step.effects.push(Effect::LifecycleAdmission {
                agent_id: run.worker.as_ref().map(|w| w.agent_id.clone()),
                agent_type: run.worker.as_ref().map(|w| w.agent_type.clone()),
                id,
                request: Box::new(notice.request),
                run_id: run.run_id.clone(),
                conversation_id: run.conversation_id.clone(),
                turn: Some(self.config.turn),
                step: Some(self.steps),
            });
        }
        Ok(self.publish(step))
    }

    pub(in crate::run_engine) fn accept_notice(&mut self, step: &mut Step, reply: Reply) -> Result<(), Fault> {
        let Phase::Notifying(pending) = std::mem::replace(&mut self.phase, Phase::Ready) else {
            return Err(Fault::CompletionKind);
        };
        let run = self.lifecycle.as_ref().ok_or(Fault::CompletionOrder)?;
        let event = pending.wave.event;
        let (mut output, _) = run
            .registry
            .settle(pending.wave, reply)
            .map_err(|_| Fault::CompletionKind)?;
        let stop = output.stop.take();
        let mut delivery = Delivery::default();
        delivery.append(event, output);
        self.accept_tool_hooks(step, delivery)?;
        if let Some(message) = stop {
            self.stop_from_hook(step, message);
        } else {
            self.phase = pending.phase;
            step.effects = pending.effects;
            step.done = pending.done;
        }
        Ok(())
    }
}
