//! Relative order of the consumer, the session hook and the two signal checks.
use super::{AgentRun, Fault, Phase, Reason, Step, listening::Moment, model_maintenance::Continuation, report::Status};
use serde::Deserialize;

// The reader waits for the first adapter next(), then for one outstanding read.
// runtimeHandle adds an async iterator in front of the consumer.
#[cfg(feature = "js-glue")]
pub(crate) const fn delivery_turns(runtime: bool) -> (f64, f64) {
    if runtime { (12.0, 5.0) } else { (9.0, 4.0) }
}

// runAgent forwards the last event of the batch before acknowledging its tool.
pub(crate) const AGENT_CALL: f64 = 0.0;

// runtimeHandle awaits the final report, projects usage and yields it through the async iterator.
#[cfg(feature = "js-glue")]
pub(crate) const RUNTIME_DELIVERY: u8 = 5;

// Let the listener react while beforeSessionStep awaits maintenance and the user callback.
pub(super) fn handoff(run: &AgentRun, effects: &[super::Effect]) -> Option<u8> {
    if !run.injected.consumer || run.injected.awaited {
        return None;
    }
    match effects {
        // The lifecycle adapter already yields to prompt review and budget warnings.
        [super::Effect::Maintain { .. }] if run.lifecycle.is_none() => Some(5),
        // runOptionalHook unwraps the callback before prepareModelRequest sees its decision.
        [super::Effect::BeforeStep { .. }] => Some(2),
        _ => None,
    }
}

#[derive(Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(super) enum Delivered {
    TurnStart,
    StepStart,
    StepEnd,
    TextDelta,
    Usage,
    SpanStart,
    SpanEnd,
    CompactionStart,
    #[serde(other)]
    Other,
}

#[derive(Deserialize)]
pub(super) struct Reaction {
    pub(super) event: Option<Delivered>,
    observed: bool,
    #[serde(default)]
    runtime: bool,
    later: bool,
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Setup {
    Pending,
    Settled,
    Projected,
}

impl Reaction {
    fn delay(&self) -> i32 {
        // run forwards the iterator once. runtimeHandle awaits both projection and delivery.
        i32::from(self.observed) + i32::from(self.later) + 2 * i32::from(self.runtime)
    }

    fn setup(&self, run: &AgentRun) -> Option<Setup> {
        let lead = match self.event? {
            // runTurn awaits emit(turn-start) before runLifecycle starts work.
            Delivered::TurnStart => 7,
            // runLifecycle skips the work handoff before a forced answer. A retry awaits onRequestError.
            Delivered::StepEnd if run.answers_only() && run.retries.retrying() => 0,
            Delivered::StepEnd if run.answers_only() => 8,
            // runToolBatch finishes the work step before runLifecycle enters the next round.
            Delivered::StepEnd if !run.retries.retrying() => 4 + i32::from(run.config.hooks.after_tool_batch),
            _ => return None,
        };
        // The hook race settles before runHook, runOptionalHook and prepareModelRequest resume.
        // The lifecycle adapter also awaits both prompt inspections, budget warnings and flush.
        let lifecycle = if run.lifecycle.is_some() { 5 } else { 0 };
        let elapsed = lead + self.delay() - run.pressure_turns() - lifecycle;
        Some(if elapsed < 0 {
            Setup::Pending
        } else if elapsed < 6 {
            Setup::Settled
        } else {
            Setup::Projected
        })
    }
}

impl AgentRun {
    /// Usage and the complete reply can travel in one packet. The adapter has finished,
    /// but a stop at usage closes the draft before any tool call is committed.
    pub(super) fn cut_reply(&mut self) {
        let Phase::Listening(Moment::Reply {
            parts, journal, calls, ..
        }) = &mut self.phase
        else {
            return;
        };
        let [
            super::HistoryEvent::Assistant {
                message, interrupted, ..
            },
        ] = journal.as_mut_slice()
        else {
            return;
        };
        *interrupted = Some(true);
        if calls.is_empty() {
            return;
        }
        calls.clear();
        parts.clear();
        let mut reply = Step::default();
        reply.events.push(super::Event::StepEnd {
            turn: self.config.turn,
            step: self.steps,
        });
        self.history.pop();
        std::sync::Arc::make_mut(message)
            .content
            .retain(|block| block.kind != "tool-call");
        if message.content.is_empty() {
            journal.clear();
        } else {
            self.history.push(message.clone());
            reply.events.push(super::Event::AssistantMessage {
                message: message.clone(),
                by_model: true,
            });
            reply
                .events
                .extend(super::assistant_events::render(message, &self.recent_tool_results));
        }
        *parts = reply.events;
    }

    pub(super) fn cut_at(&mut self, event: Option<Delivered>) {
        match (&mut self.phase, event) {
            (Phase::Listening(Moment::Failed { settled, .. }), Some(Delivered::SpanEnd)) => *settled = false,
            (_, Some(Delivered::Usage)) => self.cut_reply(),
            _ => (),
        }
    }

    fn pressure_turns(&self) -> i32 {
        let Some(policy) = self.maintenance.as_ref().filter(|policy| policy.is_auto()) else {
            return 0;
        };
        // beforeStep -> maintainPressure -> compactIfNeeded -> compactWithLifecycle -> candidate.
        // candidate exits early for a single message. resolveBudget awaits its cached value
        // or the additional registry race on a cache miss.
        if self.history.len() < 2 {
            4
        } else if policy.budget_known {
            5
        } else {
            9
        }
    }

    pub(super) fn setup_at(&self, reaction: Option<&Reaction>) -> Option<Setup> {
        if !self.session_operations || self.injected.awaited || self.context.is_some() {
            return None;
        }
        let reaction = reaction?;
        // The compactor has committed the summary. Its span closes before beforeSessionStep returns.
        if matches!(
            self.maintenance_receipt,
            Some(super::maintenance_rounds::Receipt::Committed(_))
        ) && reaction.event == Some(Delivered::SpanEnd)
            && reaction.later
        {
            return Some(Setup::Settled);
        }
        reaction.setup(self)
    }

    /// The session runs the user's callback inside the same promise as pressure maintenance.
    pub(super) fn interrupt_setup(&mut self, setup: Option<Setup>, performed: bool) -> Result<Option<Step>, Fault> {
        let Some(stage) = setup else {
            self.settle_opening(performed);
            return Ok(None);
        };
        match self.phase {
            Phase::Listening(Moment::Request { .. }) if stage == Setup::Pending => {
                self.tallies.memory.record(Status::Success);
                self.tallies.hooks.record(Status::Aborted);
                let mut step = Step {
                    cut_off_hook: true,
                    ..Step::default()
                };
                self.abort_hook(&mut step);
                return Ok(Some(self.publish(step)));
            }
            Phase::Listening(Moment::Request { .. }) => self.injected.setup = Some(stage),
            Phase::Maintaining(Continuation::BeforeStep) if performed => {
                if self.config.hooks.needs_before_step() {
                    let mut step = Step::default();
                    self.cancel_pressure();
                    self.injected.setup = Some(stage);
                    self.dispatch_before_step(&mut step)?;
                    return Ok(Some(self.publish(step)));
                }
                if stage != Setup::Pending {
                    self.cancel_pressure();
                    self.tallies.hooks.record(Status::Success);
                }
            }
            Phase::BeforeStep(_) if performed && stage != Setup::Pending => {
                self.record_hook(Status::Success, None);
                self.pending.clear();
                if stage == Setup::Projected {
                    let mut step = Step::default();
                    self.before_step(&mut step, None)?;
                    return Ok(Some(self.publish(step)));
                }
                self.phase = Phase::Ready;
            }
            _ => (),
        }
        Ok(None)
    }

    fn cancel_pressure(&mut self) {
        if let Some(policy) = &mut self.maintenance {
            policy.complete(
                self.maintenance_receipt
                    .take()
                    .unwrap_or(super::maintenance_rounds::Receipt::Skipped),
            );
            policy.cancel();
        }
        self.pending.clear();
        self.phase = Phase::Ready;
    }

    pub(super) fn finish_interrupted_setup(&mut self, step: &mut Step) -> Result<(), Fault> {
        if self.injected.setup.take() == Some(Setup::Pending) {
            self.record_hook(Status::Aborted, None);
            step.cut_off_hook = true;
            self.abort_hook(step);
        } else {
            self.record_hook(Status::Success, None);
            self.phase = Phase::Ready;
            self.consider_terminal(step, Reason::Aborted)?;
        }
        Ok(())
    }
}
