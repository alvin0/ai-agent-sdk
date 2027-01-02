//! Preserve the exact pending operations while a lifecycle notification is in flight.
use super::{
    Event,
    admission::{Delivery, Request},
    dispatch::{Reply, Wave},
    session::{End, Intent},
    work::Run,
};
use crate::{
    agent_loop::run_errors,
    model::Message,
    run_engine::{
        AgentRun, BrokeOff, Effect, Event as EngineEvent, FailureDiagnostic, Fault, ModelFailure, Outcome, Phase,
        Reason, Step, failure_span::HostFailure, observation::hooks::Hook, session_stream::tells_end,
    },
};

pub(super) struct Notice {
    wave: Wave,
    request: Request,
}

pub(in crate::run_engine) struct Pending {
    pub(super) wave: Wave,
    pub(super) phase: Phase,
    effects: Vec<Effect>,
    pub(super) done: Option<Outcome>,
    host_failure: Option<HostFailure>,
    /// What earlier hooks said behind the end of the turn.
    pub(super) said: Vec<EngineEvent>,
    /// The next step begins behind the hook.
    begins: bool,
    /// The turn is over, and the consumer hears so before the session ends.
    ended: bool,
}

impl Pending {
    /// How the turn ended behind which the hook runs.
    pub(in crate::run_engine) fn outcome(&self) -> Option<&Outcome> {
        self.done.as_ref()
    }
}

const BUDGET: &str = "budget-warning";

/// The id and the text of a reminder that a budget runs out.
fn reminder(message: &Message) -> Option<(&str, String)> {
    let source = message.extra.get("source")?;
    let app = source.get("kind")?.as_str()? == "app";
    let guard = source.get("producer")?.as_str()?;
    if !app
        || !matches!(
            guard,
            "tool-loop-token-guard" | "tool-loop-step-guard" | "tool-loop-budget-guard"
        )
    {
        return None;
    }
    let lines = message.content.iter().filter(|block| block.kind == "text");
    let lines = lines.filter_map(|block| block.fields.get("text")?.as_str());
    let id = message.extra.get("id")?.as_str()?;
    Some((id, lines.collect::<Vec<_>>().join("\n")))
}

impl Run {
    /// The session ends with a run that fails, and behind the only run of a session.
    /// It does not end with a run that its caller `cut` off.
    fn session_end(&mut self, done: &Outcome, cut: bool) -> Option<Notice> {
        if self.standalone || self.closed.is_some() {
            return None;
        }
        let failed = done.reason.name() == "error" && !done.hook_aborted && !cut;
        let reason = match (failed, self.once) {
            (true, _) => End::Error,
            (false, true) => End::Close,
            _ => return None,
        };
        self.closed = Some(reason);
        let wave = self.registry.wave(Event::SessionEnd, Some(reason.name()))?;
        Some(Notice {
            request: Request::for_intent(wave.clone(), Intent::End { reason }),
            wave,
        })
    }
}

impl Pending {
    /// The turn ended before the hook started.
    pub(in crate::run_engine) const fn ended(&self) -> bool {
        self.done.is_some()
    }
}

/// What the hooks hear about the error that ended a run, and the code that the error itself
/// has. They do not hear about an error that a hook caused on purpose.
fn told_failure(reason: &Reason, thrown: Option<&HostFailure>) -> Option<(Reason, Option<String>)> {
    let diagnostic = thrown.and_then(|thrown| thrown.diagnostic.as_ref());
    let (code, message) = match reason {
        Reason::Error { failure } if !failure.is_thrown() => {
            let told = (reason.clone(), Some(failure.code.clone()));
            return (failure.code != ModelFailure::HOOK_STOP).then_some(told);
        }
        Reason::Error { failure } => (None, failure.message.as_str()),
        Reason::HistoryLimit { message } => (None, message.as_str()),
        Reason::HostFailure { .. } => (
            diagnostic.and_then(FailureDiagnostic::code),
            diagnostic.map_or(run_errors::UNKNOWN, FailureDiagnostic::message),
        ),
        _ => return None,
    };
    if matches!(code, Some(ModelFailure::HOOK_STOP | "LIFECYCLE_MODEL_SWITCH_DENIED")) {
        return None;
    }
    let failure = ModelFailure::local(code.unwrap_or("TURN_RUNTIME_ERROR"), message.to_owned());
    Some((Reason::Error { failure }, code.map(Into::into)))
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

    pub(in crate::run_engine) fn notify_terminal(&mut self, reason: &Reason, failure: Option<&HostFailure>) {
        let aborted = self.told.aborted;
        let Some(run) = self.lifecycle.as_mut() else { return };
        if run.worker_stop_step != Some(self.steps)
            && let Some(worker) = run.worker.clone()
            && let Some(wave) = run.registry.wave(Event::SubagentStop, Some(&worker.agent_type))
        {
            run.worker_stop_step = Some(self.steps);
            let intent = Intent::SubagentStop {
                worker,
                last_assistant_message: if matches!(reason, Reason::Aborted) || reason.is_thrown() {
                    String::new()
                } else {
                    self.text.to_string()
                },
                stop_hook_active: run.stop_continuations != 0,
            };
            run.notices.push_back(Notice {
                request: Request::for_intent(wave.clone(), intent),
                wave,
            });
        }
        let discovery = matches!(self.opened.skills, Some(super::super::report::Status::Error));
        if let Some((reason, code)) = told_failure(reason, failure).filter(|_| !aborted && !discovery)
            && let Some(wave) = run.registry.wave(Event::StopFailure, code.as_deref())
        {
            run.notices.push_back(Notice {
                request: Request::failure(wave.clone(), reason, code.is_none()),
                wave,
            });
        }
        if let Reason::BudgetExhausted { budget, .. } = reason {
            self.queue_notice(BUDGET, || format!("Run budget exhausted: {}", budget.label()));
        }
    }

    pub(in crate::run_engine) fn publish_with_notices(&mut self, mut step: Step) -> Result<Step, Fault> {
        let notified = matches!(self.phase, Phase::Notifying(_));
        let cut = self.told.cut_off.is_some();
        let run = self.lifecycle.as_mut().filter(|_| !notified);
        let end = |run: &mut Run| run.session_end(step.done.as_ref()?, cut);
        let notice = run.and_then(|run| run.notices.pop_front().or_else(|| end(run)));
        if let Some(notice) = notice {
            self.notify(&mut step, notice, false)?;
        } else if step.done.is_none() {
            step.closing_events = 0;
        }
        Ok(self.publish(step))
    }

    /// After an abort only the hooks run that hear about every end.
    pub(in crate::run_engine) fn publish_aborted(&mut self, step: Step) -> Result<Step, Fault> {
        let aborted = self.told.aborted
            || step
                .done
                .as_ref()
                .is_some_and(|done| matches!(done.reason, Reason::Aborted));
        if let Some(run) = self.lifecycle.as_mut().filter(|_| aborted) {
            run.notices.retain(|notice| notice.request.survives_abort());
        }
        self.publish_with_notices(step)
    }

    /// The step before the next request begins with its hooks. They hear once about each reminder
    /// that the request shows, also about one of an earlier run. Returns whether a hook runs now.
    pub(in crate::run_engine) fn announce_reminder(&mut self, step: &mut Step) -> Result<bool, Fault> {
        let begun = (self.config.turn, self.steps);
        let Some(run) = self.lifecycle.as_mut() else {
            return Ok(false);
        };
        run.begun = Some(begun);
        run.asked_stop = false;
        let Some(wave) = run.registry.wave(Event::Notification, Some(BUDGET)) else {
            return Ok(false);
        };
        let mut reminders = self.history.iter().filter_map(|message| reminder(message));
        let Some((id, text)) = reminders.find(|(id, _)| !run.reminded.contains(*id)) else {
            return Ok(false);
        };
        run.reminded.insert(id.to_owned());
        let request = Request::notification(wave.clone(), BUDGET, text);
        self.notify(step, Notice { wave, request }, true)?;
        Ok(true)
    }

    /// Take back the hook that this step would call. Nobody heard of a step that the history refused.
    pub(in crate::run_engine) fn recall_notice(&mut self, step: &mut Step) {
        let phase = std::mem::replace(&mut self.phase, Phase::Ready);
        let Phase::Notifying(pending) = phase else {
            self.phase = phase;
            return;
        };
        let pending = *pending;
        self.phase = pending.phase;
        self.pending.clear();
        step.done = pending.done;
        step.host_failure = pending.host_failure;
        if let Some(run) = &mut self.lifecycle {
            run.recall(pending.wave.event);
        }
    }

    /// The trace closes before the terminal notice. Its reply can still change the public outcome.
    pub(in crate::run_engine) fn reporting_end(&self) -> Option<&Outcome> {
        match &self.phase {
            Phase::Notifying(pending) if matches!(pending.wave.event, Event::StopFailure | Event::Notification) => {
                pending.outcome()
            }
            _ => None,
        }
    }

    pub(in crate::run_engine) fn reported_failure(&self) -> Option<&HostFailure> {
        match &self.phase {
            Phase::Notifying(pending) => pending.host_failure.as_ref(),
            _ => None,
        }
    }

    /// The outcome of the turn while a hook hears of the end of the session.
    pub(in crate::run_engine) fn told_end(&self) -> Option<&Outcome> {
        match &self.phase {
            Phase::Notifying(pending) if pending.ended => pending.done.as_ref(),
            _ => None,
        }
    }

    fn notify(&mut self, step: &mut Step, notice: Notice, begins: bool) -> Result<(), Fault> {
        let id = self.next_id()?;
        let ended =
            notice.wave.event == Event::SessionEnd && self.opened.events && step.done.as_ref().is_some_and(tells_end);
        let closing = if ended {
            0
        } else {
            std::mem::take(&mut step.closing_events)
        };
        let run = self.lifecycle.as_ref().ok_or(Fault::CompletionOrder)?;
        let place = if notice.wave.event == Event::SessionEnd {
            run.begun
        } else {
            Some((self.config.turn, self.steps))
        };
        let (turn, number) = place.unzip();
        self.phase = Phase::Notifying(Box::new(Pending {
            phase: std::mem::replace(&mut self.phase, Phase::Ready),
            wave: notice.wave,
            effects: std::mem::take(&mut step.effects),
            done: step.done.take(),
            host_failure: step.host_failure.take(),
            said: step.events.split_off(step.events.len() - closing),
            begins,
            ended,
        }));
        step.effects.push(Effect::LifecycleAdmission {
            agent_id: run.worker.as_ref().map(|w| w.agent_id.clone()),
            agent_type: run.worker.as_ref().map(|w| w.agent_type.clone()),
            id,
            request: Box::new(notice.request),
            run_id: run.run_id.clone(),
            conversation_id: run.conversation_id.clone(),
            turn,
            step: number,
        });
        Ok(())
    }

    pub(in crate::run_engine) fn accept_notice(&mut self, step: &mut Step, reply: Reply) -> Result<(), Fault> {
        let Phase::Notifying(pending) = std::mem::replace(&mut self.phase, Phase::Ready) else {
            return Err(Fault::CompletionKind);
        };
        let mut pending = *pending;
        let run = self.lifecycle.as_ref().ok_or(Fault::CompletionOrder)?;
        let event = pending.wave.event;
        let (mut output, _) = run
            .registry
            .settle(pending.wave, reply)
            .map_err(|_| Fault::CompletionKind)?;
        // Nothing is left to stop at the end of the session or behind an error of a callback.
        let broken = pending.done.as_ref().is_some_and(|done| done.reason.is_thrown());
        let over = event == Event::SessionEnd || (event == Event::StopFailure && broken);
        let stop = output.stop.take().filter(|_| !over);
        let mut delivery = Delivery::default();
        delivery.append(event, output);
        let before = step.events.len();
        self.accept_tool_hooks(step, delivery)?;
        self.phase = pending.phase;
        if pending.done.is_some() {
            step.closing_events = pending.said.len() + step.events.len() - before;
            step.events.splice(before..before, std::mem::take(&mut pending.said));
        }
        if pending.begins {
            return self.begin_behind_notice(step, stop);
        }
        if let ([Effect::UserInputWait { slot, .. }], Some(message)) = (pending.effects.as_slice(), &stop) {
            if let Some(run) = self.lifecycle.as_mut() {
                run.stopped.get_or_insert_with(|| message.clone());
            }
            return self.stop_question(step, *slot, message.clone());
        }
        if let Some(message) = stop {
            // The end that the turn had already stays in its trace.
            self.stop_from_hook(step, message);
            if let (Some(outcome), Some(ended)) = (&mut step.done, pending.done) {
                outcome.text = ended.text;
                outcome.broke_off = Some(BrokeOff::Ended(ended.reason));
            }
        } else {
            if pending.done.is_none() {
                step.closing_events = pending.said.len();
                step.events.append(&mut pending.said);
            }
            step.effects = pending.effects;
            step.done = pending.done;
            step.host_failure = pending.host_failure;
        }
        Ok(())
    }

    fn begin_behind_notice(&mut self, step: &mut Step, stop: Option<String>) -> Result<(), Fault> {
        // A stop is sticky, but the before-step hook checks it only after all
        // reminders visible at this boundary have been delivered.
        if let Some(message) = stop {
            self.lifecycle
                .as_mut()
                .ok_or(Fault::CompletionOrder)?
                .stopped
                .get_or_insert(message);
        }
        let Some(message) = self.lifecycle_stopped() else {
            return self.dispatch_before_step(step);
        };
        if self.announce_reminder(step)? {
            return Ok(());
        }
        // The hook of the step counts when it starts the request.
        self.imply_hook(Hook::BeforeStep);
        self.stop_inside_hook(step, message);
        Ok(())
    }
}
