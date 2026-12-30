//! The places where a run waits for the reaction of the consumer of its events.
//! An abort or an input from there counts before the run goes on.
use super::{
    AgentRun, Effect, Event, Fault, ModelStage, Phase, Reason, Step, ToolCall, protocol::BatchCall, report::Status,
};

pub(in crate::run_engine) enum Moment {
    /// The run is open, but its turn has not begun.
    Start,
    /// The answer stands. The deep-mode prompt has been written, but no work step has begun.
    FollowUp,
    /// The step is over. The remaining events follow admission of the reply.
    /// Its tools have not started, and the turn has not ended.
    Reply {
        finish: String,
        calls: Vec<ToolCall>,
        parts: Vec<Event>,
        journal: Vec<super::HistoryEvent>,
    },
    /// All parts of the answer are out, and it ends the turn. An abort still counts, an input does not.
    Parts { finish: String },
    /// The results of the tools are out. The hook behind them has not started.
    Batch {
        conclusion: Option<String>,
        calls: Vec<BatchCall>,
    },
    /// The results of the tools are out. Lifecycle hooks are there, but none hears of the batch.
    Quiet { conclusion: Option<String> },
    /// The results of the tools are out, but the next request is not.
    Results { conclusion: Option<String> },
    /// The input of the next request is complete, but the request has not begun.
    Request { advance_work: bool },
    /// The request failed, and the turn ends with that. No hook has heard of the end.
    /// A reaction to the end of the step comes too late to change it.
    Failed { reason: Reason, settled: bool },
}

impl AgentRun {
    pub(super) fn hear(&mut self, step: &mut Step, moment: Moment) -> Result<(), Fault> {
        step.effects.push(Effect::Listen { id: self.next_id()? });
        self.phase = Phase::Listening(moment);
        Ok(())
    }

    pub(super) fn begin_turn(&mut self, step: &mut Step) -> Result<(), Fault> {
        self.opened.events = true;
        if self.injected.consumer || self.opened.cut_off {
            self.hear(step, Moment::Start)
        } else {
            self.enter_turn(step)
        }
    }

    fn enter_turn(&mut self, step: &mut Step) -> Result<(), Fault> {
        self.announce_turn(step);
        if !self.config.hooks.needs_before_step() && self.context_ready() {
            self.commit_lifecycle_context(step)?;
        }
        self.next_model(step)
    }

    pub(super) fn reviews_prompts(&self) -> bool {
        self.lifecycle
            .as_ref()
            .is_some_and(|life| life.registry.has(super::lifecycle_hooks::Event::UserPromptSubmit))
    }

    // Context from prompts injected during admission belongs to the same message.
    fn context_ready(&self) -> bool {
        self.lifecycle.as_ref().is_some_and(|life| {
            !life.inbox.context.is_empty()
                && (!self.reviews_prompts()
                    || (self.injected.count() == 0 && life.inspected.pending(&self.history).is_empty()))
        })
    }

    pub(super) fn leave_reply(&mut self, step: &mut Step, finish: String, calls: Vec<ToolCall>) -> Result<(), Fault> {
        if self.injected.consumer && finish != "aborted" {
            let journal = if self.injected.awaited || !step.replacements.is_empty() {
                Vec::new()
            } else if matches!(step.history.as_slice(), [super::HistoryEvent::Assistant { .. }]) {
                std::mem::take(&mut step.history)
            } else {
                Vec::new()
            };
            // A pending assistant write may be refused, including after an append
            // from the usage listener. Keep the events of that row with the write.
            let parts = if !journal.is_empty()
                || (!calls.is_empty() && matches!(step.events.last(), Some(Event::AssistantMessage { .. })))
            {
                reply_parts(step)
            } else if self.opened.surface.shows_literal_text() || (self.injected.awaited && self.has_completion_gate())
            {
                Vec::new()
            } else {
                let last = step.events.iter().rposition(|event| !is_part(event));
                let first = last.map_or(0, |last| last.saturating_add(1));
                step.events.split_off(first.max(step.events.len().saturating_sub(1)))
            };
            self.hear(
                step,
                Moment::Reply {
                    finish,
                    calls,
                    parts,
                    journal,
                },
            )
        } else {
            self.finish_model(step, &finish, calls)
        }
    }

    pub(super) fn leave_failure(&mut self, step: &mut Step, reason: Reason) -> Result<(), Fault> {
        if self.injected.consumer && !step.events.is_empty() {
            let settled = matches!(step.events.last(), Some(Event::StepEnd { .. }));
            self.hear(step, Moment::Failed { reason, settled })
        } else {
            self.consider_terminal(step, reason)
        }
    }

    pub(super) fn leave_batch(
        &mut self,
        step: &mut Step,
        conclusion: Option<String>,
        calls: Vec<BatchCall>,
    ) -> Result<(), Fault> {
        if self.injected.awaited {
            self.hear(step, Moment::Batch { conclusion, calls })
        } else {
            self.phase = Phase::AfterToolBatch(conclusion);
            self.announce_batch(step, calls, false)
        }
    }

    pub(super) fn leave_quiet_batch(&mut self, step: &mut Step, conclusion: Option<String>) -> Result<(), Fault> {
        if self.lifecycle.is_none() {
            self.leave_tools(step, conclusion)
        } else if self.injected.consumer && self.lifecycle_stopped().is_none() {
            self.hear(step, Moment::Quiet { conclusion })
        } else {
            self.finish_quiet_batch(step, conclusion)
        }
    }

    fn finish_quiet_batch(&mut self, step: &mut Step, conclusion: Option<String>) -> Result<(), Fault> {
        if self.imply_batch_hook(step) {
            return Ok(());
        }
        self.finish_tool_batch(step, conclusion)
    }

    pub(super) fn leave_tools(&mut self, step: &mut Step, conclusion: Option<String>) -> Result<(), Fault> {
        if self.injected.consumer {
            self.hear(step, Moment::Results { conclusion })
        } else {
            self.finish_tool_batch(step, conclusion)
        }
    }

    pub(super) fn leave_input(&mut self, step: &mut Step, advance_work: bool) -> Result<(), Fault> {
        // A retry may still owe the consumer the step-end of the failed request.
        if self.injected.consumer && (!step.events.is_empty() || self.retries.retrying()) {
            self.injected.late = !self.waits_before_request();
            if self.injected.late {
                self.project_injected(step);
            }
            self.hear(step, Moment::Request { advance_work })
        } else {
            self.begin_request(step, advance_work)
        }
    }

    pub(super) fn listened(&mut self, step: &mut Step) -> Result<(), Fault> {
        let Phase::Listening(moment) = std::mem::replace(&mut self.phase, Phase::Ready) else {
            return Err(Fault::CompletionKind);
        };
        match moment {
            Moment::Start => self.enter_turn(step),
            Moment::FollowUp => self.next_model(step),
            Moment::Reply {
                finish,
                calls,
                parts,
                journal,
            } => {
                // An injection or abort at assistant-message can still change
                // the next action. Only the last part travels with that action.
                if parts.len() > 1 {
                    step.events.extend(parts);
                    self.leave_reply(step, finish, calls)?;
                    step.history.extend(journal);
                    return Ok(());
                }
                step.history.extend(journal);
                let ends = !parts.is_empty() && self.ends_with_reply(&finish, &calls);
                step.events.extend(parts);
                if ends {
                    self.hear(step, Moment::Parts { finish })
                } else {
                    self.finish_model(step, &finish, calls)
                }
            }
            Moment::Parts { finish } => {
                self.injected.late = true;
                self.finish_model(step, &finish, Vec::new())
            }
            Moment::Batch { conclusion, calls } => {
                self.phase = Phase::AfterToolBatch(conclusion);
                self.announce_batch(step, calls, false)
            }
            Moment::Quiet { conclusion } => self.finish_quiet_batch(step, conclusion),
            Moment::Results { conclusion } => self.finish_tool_batch(step, conclusion),
            Moment::Request { advance_work } => self.begin_request(step, advance_work),
            Moment::Failed { reason, .. } => self.consider_terminal(step, reason),
        }
    }

    /// Close the part of the turn that the consumer stopped.
    /// Returns whether the turn ends here.
    pub(super) fn abort_listening(&mut self, step: &mut Step) -> Result<bool, Fault> {
        if !matches!(self.phase, Phase::Listening(_)) {
            return Ok(true);
        }
        let Phase::Listening(moment) = std::mem::replace(&mut self.phase, Phase::Ready) else {
            return Ok(true);
        };
        match moment {
            Moment::Start => self.announce_turn(step),
            Moment::FollowUp => {
                self.finish(step, Reason::Completed);
                return Ok(false);
            }
            Moment::Failed { settled: false, .. } => {}
            // The turn is over. Only the run ends as aborted.
            Moment::Failed { reason, settled: true } => {
                self.consider_terminal(step, reason)?;
                return Ok(false);
            }
            Moment::Parts { .. } if self.injected.team_lead => {
                // The team's turn-end hook is still awaiting its inbox.
                self.abort_hook(step);
                return Ok(false);
            }
            Moment::Parts { finish } => {
                self.injected.late = true;
                self.finish_model(step, &finish, Vec::new())?;
                return Ok(false);
            }
            Moment::Batch { calls, .. } => {
                self.phase = Phase::AfterToolBatch(None);
                self.announce_batch(step, calls, true)?;
                return Ok(false);
            }
            // The abort reaches the hook of the SDK behind the batch.
            Moment::Quiet { .. } => {
                self.end_aborted_batch(step, Vec::new())?;
                return Ok(false);
            }
            Moment::Results { .. } => self.close_tool_step(step),
            Moment::Reply {
                calls, parts, journal, ..
            } => {
                // The tool scheduler has not accepted this batch.
                self.history_needs_pairing |= !calls.is_empty();
                step.history.extend(journal);
                step.events.extend(parts);
            }
            // The first request of a turn opens before the turn looks at its signal.
            // The host stops it before it reaches the model.
            Moment::Request { advance_work } if self.opens_before_abort() => {
                self.abort_first_request(step, advance_work)?;
                return Ok(false);
            }
            Moment::Request { .. } => {
                let checked = u64::from(self.session_operations && !self.retries.retrying());
                self.tallies.memory.record_successes(checked);
                self.tallies.hooks.record_successes(checked);
            }
        }
        Ok(true)
    }

    fn abort_first_request(&mut self, step: &mut Step, advance_work: bool) -> Result<(), Fault> {
        self.begin_request(step, advance_work)?;
        if matches!(self.phase, Phase::BeforeStep(_)) {
            step.effects.clear();
            self.tallies.hooks.record(Status::Success);
            self.before_step(step, None)?;
        }
        Ok(())
    }

    /// Whether the first request of the turn opens before the turn looks at its signal.
    fn opens_before_abort(&self) -> bool {
        if let Some(stage) = self.injected.setup {
            return stage == super::abort_moment::Setup::Projected;
        }
        if self.injected.awaited {
            return !self.opened.surface.shows_literal_text() && !self.config.hooks.needs_before_step();
        }
        self.steps == 0 && self.lifecycle.is_none()
    }

    fn announce_turn(&mut self, step: &mut Step) {
        self.opened.turn = true;
        self.opened.skills = Some(Status::Success);
        if self.config.emit_events {
            step.events.push(Event::TurnStart { turn: self.config.turn });
        }
    }
}

impl AgentRun {
    /// Whether nothing but the end of the turn follows a reply.
    fn ends_with_reply(&self, finish: &str, calls: &[ToolCall]) -> bool {
        finish == "stop"
            && calls.is_empty()
            && self.model_stage == ModelStage::Standard
            && !self.usage_required
            && self.token_stop.is_none()
            && !self.has_completion_gate()
            && !self.confirmation_window()
            && !self.continue_for_steering()
    }
}

fn is_part(event: &Event) -> bool {
    matches!(
        event,
        Event::AssistantText { .. } | Event::AssistantReasoning { .. } | Event::AssistantNativeTool { .. }
    )
}

fn reply_parts(step: &mut Step) -> Vec<Event> {
    if let Some(first) = step
        .events
        .iter()
        .rposition(|e| matches!(e, Event::AssistantMessage { .. }))
    {
        let parts = step.events.split_off(first);
        if let Some(Event::AssistantMessage {
            message,
            by_model: true,
        }) = parts.first()
        {
            step.reply = Some(message.clone());
        }
        return parts;
    }
    Vec::new()
}
