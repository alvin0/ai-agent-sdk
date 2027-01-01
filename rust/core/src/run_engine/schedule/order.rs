//! A call is announced when it starts. An exclusive call starts after the calls before it
//! have settled, so nobody hears of it earlier.
use super::{AgentRun, Effect, Fault, Mode, Preparation, SlotId, Step, ToolCall, ToolOutcome, ToolPreparation};
use super::{Pending, Phase, Transition, announce_tool};
use crate::run_engine::{
    Event, ToolId,
    catalog::Registration,
    loop_guard::is_reused,
    tool_deadline::{BodyDeadline, ToolDeadline},
};
use crate::team::managed_catalog::Tool as Control;

/// A call that waits for its announcement.
pub(super) struct Deferred {
    pub(super) call: ToolCall,
    /// What the host found out about it, unless it has to look again.
    preparation: Option<ToolPreparation>,
}

impl AgentRun {
    pub(super) fn prepare_action(
        &mut self,
        step: &mut Step,
        slot: SlotId,
        call: ToolCall,
    ) -> Result<Transition, Fault> {
        if !self.scheduled()?.queue.occupied() {
            if let Some(tool) = self.preview_tool(&call) {
                self.scheduled()?.group.first = Some((slot, call.clone()));
                let (_, pipeline) = self.call_deadlines(slot, tool, &call.tool_name)?;
                return self.ask_host((slot, call), tool.id, (pipeline, false));
            }
            return self.open_call(step, slot, call);
        }
        // Only a classified tool can run beside the calls before it, and only the host
        // knows whether this call does.
        let beside = self.scheduled()?.beside;
        let classified = self
            .offered_tool(&call.tool_name)
            .filter(|tool| asks_mode(tool, beside));
        self.scheduled()?.deferred = Some(Deferred {
            call: call.clone(),
            preparation: None,
        });
        let Some(tool) = classified else {
            return Ok(Transition::Rust(self.scheduled()?.queue.hold(slot)?));
        };
        let (_, pipeline) = self.call_deadlines(slot, tool, &call.tool_name)?;
        self.ask_host((slot, call), tool.id, (pipeline, false))
    }

    /// The calls before a held one have settled.
    pub(super) fn resume_action(&mut self, step: &mut Step, slot: SlotId) -> Result<Transition, Fault> {
        let deferred = self.scheduled()?.deferred.take().ok_or(Fault::CompletionOrder)?;
        let Some(preparation) = deferred.preparation else {
            return self.open_call(step, slot, deferred.call);
        };
        let refused = self.announce_call(step, slot, &deferred.call)?;
        self.scheduled()?.refused = refused;
        self.apply_preparation(step, slot, preparation)?;
        Ok(Transition::Published)
    }

    /// Return the preparation of a call that can start now.
    pub(super) fn admit_preparation(
        &mut self,
        step: &mut Step,
        slot: SlotId,
        preparation: ToolPreparation,
    ) -> Result<Option<ToolPreparation>, Fault> {
        let Some(mut deferred) = self.scheduled()?.deferred.take() else {
            return Ok(Some(preparation));
        };
        self.scheduled()?.group.current = Some(slot);
        if self.preparation_mode(&deferred.call.tool_name, &preparation) == Mode::Parallel {
            let refused = self.announce_call(step, slot, &deferred.call)?;
            self.scheduled()?.refused = refused;
            return Ok(Some(preparation));
        }
        let scheduled = self.scheduled()?;
        // A change to shared state while waiting must not re-run the parser or classifier.
        deferred.preparation = Some(preparation);
        scheduled.deferred = Some(deferred);
        let action = scheduled.queue.hold(slot)?;
        self.issue_action(step, action)?;
        Ok(None)
    }

    fn open_call(&mut self, step: &mut Step, slot: SlotId, call: ToolCall) -> Result<Transition, Fault> {
        let refused = self.announce_call(step, slot, &call)?;
        if self.scheduled()?.aborted {
            let result = refused.ok_or(Fault::CompletionOrder)?;
            return Ok(Transition::Rust(self.scheduled()?.decline(
                slot,
                Mode::Exclusive,
                result,
            )?));
        }
        let tool = self.offered_tool(&call.tool_name);
        let hosted = self.hosts_control(&call.tool_name);
        let refused = refused.or_else(|| {
            let control = tool?.control?;
            if hosted || !self.has_tool_policies() {
                return None;
            }
            crate::run_engine::session::validate_control(control, &call.raw_arguments)
        });
        let scheduled = self.scheduled()?;
        if let Some(result) = refused {
            // The mode of a refused call still decides what may run beside it.
            let beside = scheduled.beside;
            let Some(tool) = tool.filter(|tool| asks_mode(tool, beside)) else {
                return Ok(Transition::Rust(scheduled.decline(slot, Mode::Exclusive, result)?));
            };
            scheduled.refused = Some(result);
            return self.ask_host((slot, call), tool.id, (None, false));
        }
        let Some(tool) = tool else {
            return Ok(Transition::Rust(scheduled.unknown_tool(slot, &call)?));
        };
        if tool.local && !hosted {
            return Ok(Transition::Rust(scheduled.queue.prepared(slot, Preparation::Local)?));
        }
        self.start_preparation(slot, call, tool)
    }

    // TaskCreated and TaskCompleted run during the board transaction. They do not
    // require preparing an application tool. Other policies still see the call.
    fn board_control(&self, call: &ToolCall, tool: Registration) -> bool {
        self.team_controls.task_queue
            && matches!(
                tool.control,
                Some(Control::TaskCreate | Control::TaskUpdate | Control::TaskList)
            )
            && !self.hosts_control(&call.tool_name)
            && self.config.tool_policy.is_empty()
            && !self.config.approval_broker
    }

    fn start_preparation(&mut self, slot: SlotId, call: ToolCall, tool: Registration) -> Result<Transition, Fault> {
        let direct = self.board_control(&call, tool)
            || !self.config.hooks.checkpoint
                && !self.has_tool_policies()
                && !self.config.custom_tool_errors
                && self.config.max_tool_calls.is_none();
        let (timeout, pipeline) = self.call_deadlines(slot, tool, &call.tool_name)?;
        let scheduled = self.scheduled()?;
        if direct && !asks_mode(&tool, scheduled.beside) && timeout.is_none() {
            let body = Preparation::Exclusive { tool: tool.id };
            return Ok(Transition::Rust(scheduled.queue.prepared(slot, body)?));
        }
        let eligible = scheduled.single && direct && !tool.budget_exempt && timeout.is_none() && pipeline.is_none();
        let program = eligible
            && self.owned_signal
            && self.message_seed.is_some()
            && self.work_clock.is_none()
            && !self.observes_tool_results()
            && self.programs.as_ref().is_some_and(|p| p.registered(&call.tool_name));
        self.ask_host((slot, call), tool.id, (pipeline, program))
    }

    pub(super) fn ask_host(
        &mut self,
        (slot, call): (SlotId, ToolCall),
        tool: ToolId,
        (pipeline, exclusive_program): (Option<ToolDeadline>, bool),
    ) -> Result<Transition, Fault> {
        let (rewrite, mode_if_matched) = self.rewriters(&call.tool_name);
        Ok(Transition::host(Effect::PrepareTool {
            exclusive_program,
            mode: rewrite.then_some(Mode::Exclusive),
            mode_if_matched,
            pipeline,
            id: self.next_id()?,
            slot,
            tool,
            call,
            turn: self.config.turn,
            step: self.steps,
        }))
    }

    /// Publish the call. Return the answer of a limit that refuses it.
    pub(super) fn announce_call(
        &mut self,
        step: &mut Step,
        slot: SlotId,
        call: &ToolCall,
    ) -> Result<Option<ToolOutcome>, Fault> {
        announce_tool(step, call, self.config.emit_events);
        if self.scheduled()?.aborted {
            self.scheduled()?.calls.insert(slot, call.clone());
            return Ok(Some(ToolOutcome {
                admitted: false,
                ..crate::run_engine::thrown::cancelled()
            }));
        }
        let tool = self.offered_tool(&call.tool_name);
        self.scheduled()?.calls.insert(slot, call.clone());
        if let Some(result) = self.confirmation_decline(&call.tool_name)? {
            return Ok(Some(result));
        }
        let refused = self.guard_or_tool_budget(slot, call, tool)?;
        if let Some(Event::ToolCall { recovered, .. }) = step.events.last_mut() {
            *recovered = refused.as_ref().is_some_and(|result| is_reused(result.meta.as_ref()));
        }
        Ok(refused)
    }

    /// A control alone is done at once. It takes time beside a tool of the host or a slow control.
    pub(super) fn runs_beside_controls(&self, calls: &[ToolCall]) -> bool {
        let offered = || calls.iter().filter_map(|call| self.offered_tool(&call.tool_name));
        offered().any(|tool| tool.control.is_some_and(Control::concurrent))
            && offered().any(|tool| {
                tool.control.map_or(tool.classify && !tool.local, |control| {
                    self.team_controls.waits(control)
                })
            })
    }

    /// Whether the lead can collect new reports before the next model request.
    /// Worker construction may be asynchronous for scheduling purposes. A spawn still owns its
    /// first settlement until the next request, so a fast worker cannot preempt an explicit wait.
    pub(in crate::run_engine) fn awaits_slow_tool(&self) -> bool {
        let Phase::ScheduledTools(scheduled) = &self.phase else {
            return false;
        };
        let body = self.pending.iter().filter_map(|pending| match pending {
            Pending::ExecuteTool(_, slot) => Some(slot),
            _ => None,
        });
        let mut running = body.chain(&scheduled.started);
        running.any(|slot| {
            let tool = scheduled
                .calls
                .get(slot)
                .and_then(|call| self.tool_catalog.get(&call.tool_name));
            tool.is_some_and(|tool| tool.control.map_or(!tool.local, Control::waits))
        })
    }

    pub(super) fn offered_tool(&self, name: &str) -> Option<Registration> {
        self.tool_catalog
            .get(name)
            .copied()
            .filter(|tool| tool.control.is_none_or(|control| self.team_controls.has(control)))
    }

    pub(super) fn has_tool_policies(&self) -> bool {
        self.lifecycle.is_some() || !self.config.tool_policy.is_empty() || self.config.approval_broker
    }

    pub(super) fn call_deadlines(
        &mut self,
        slot: SlotId,
        tool: Registration,
        name: &str,
    ) -> Result<(Option<ToolDeadline>, Option<ToolDeadline>), Fault> {
        let staged = self.config.hooks.checkpoint || self.has_tool_policies();
        let duration = tool.pipeline(self.config.max_tool_duration);
        let body = match tool.control {
            Some(Control::Spawn) => self
                .team_controls
                .spawn_timeout_ms
                .and_then(|ms| BodyDeadline::new(f64::from(ms))),
            _ => tool.timeout,
        };
        let program = duration.is_some() && self.programs.as_ref().is_some_and(|p| p.registered(name));
        Ok(self
            .scheduled()?
            .set_deadline(slot, (body, duration), (staged, program)))
    }
}

impl AgentRun {
    /// Whether the call goes to a control of the deep mode. The policies of the application do not
    /// decide about it.
    pub(in crate::run_engine) fn is_control(&self, name: &str) -> bool {
        self.tool_catalog.get(name).is_some_and(|tool| tool.local)
    }

    fn rewriters(&self, name: &str) -> (bool, Vec<u32>) {
        self.lifecycle
            .as_ref()
            .and_then(|run| run.tool_hooks(name))
            .map(|hooks| hooks.rewriters())
            .unwrap_or_default()
    }

    /// A call that cannot run is exclusive, and so is a call with a hook that can replace its arguments.
    pub(super) fn preparation_mode(&self, name: &str, preparation: &ToolPreparation) -> Mode {
        match preparation {
            ToolPreparation::Ready { mode, .. } => match self.rewriters(name) {
                (true, tests) if tests.is_empty() => Mode::Exclusive,
                _ => *mode,
            },
            ToolPreparation::Failed { .. } => Mode::Exclusive,
        }
    }

    /// Hooks that hear about each tool call also hear about a control. They need its arguments as
    /// a value of the host.
    fn hosts_control(&self, name: &str) -> bool {
        self.config.hooks.checkpoint || self.lifecycle.as_ref().is_some_and(|run| run.hears_tool(name))
    }
}

fn asks_mode(tool: &Registration, beside: bool) -> bool {
    let control = beside && tool.control.is_some_and(Control::concurrent);
    (tool.classify || control) && !tool.local
}
