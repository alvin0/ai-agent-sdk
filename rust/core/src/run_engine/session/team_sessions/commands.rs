//! Decode one batch and publish Rust-driven completions without host callbacks.
mod admission;
pub(super) mod codec;
mod publication;
pub(super) mod replies;
use replies::{Replies, Shape};
pub(super) mod settlement;
pub(super) mod update;

use super::coordinator::{meeting::Tick, start_mail::handoff_error};
use super::wait_tools::WaitEnd;
use super::{
    JsonSession, JsonTeamSessions, ManagedFault, MemberId, local_loop::WaitOutcome, waits::Request,
    worker_setup::continuations::Released,
};
use crate::run_engine::{
    Fault, Step,
    protocol::EffectId,
    session::{Stamp, managed_members::WorkerTerminal},
    wire::WireFault,
};
use codec::{Command, Timer};

#[derive(serde::Deserialize)]
struct CloseStamp {
    #[serde(default)]
    expired: bool,
    stamp: Stamp,
}

impl JsonTeamSessions {
    pub(super) fn publish_worker_close(&mut self, member: MemberId, packet: &str) -> Result<String, ManagedFault> {
        let CloseStamp { stamp, expired } = crate::run_engine::wire::decode(packet)?;
        if expired {
            let ready = self.0.close_deadline(member, &stamp)?;
            return self.publish_wait_boundary(&(), ready);
        }
        let close = self.0.close_worker(member, &stamp, false)?;
        self.publish_wait_boundary(&close.previous, close.ready)
    }

    pub(in crate::run_engine::session::team_sessions) fn publish_wait_boundary<T: serde::Serialize>(
        &mut self,
        value: &T,
        mut ready: Vec<MemberId>,
    ) -> Result<String, ManagedFault> {
        let value = serde_json::to_string(value).map_err(WireFault::Output)?;
        let mut output = format!("{{\"value\":{value},\"members\":[]");
        let woken = self.write_wait_wakes(&mut output, &mut ready)?;
        self.write_update(&mut output, &ready, [false, woken])?;
        Ok(crate::js_json_utf16::decode_with(output, true))
    }

    /// Write the replies of the calls that stopped waiting. Tell if there are any.
    fn write_wait_wakes(&mut self, output: &mut String, ready: &mut Vec<MemberId>) -> Result<bool, ManagedFault> {
        let mut first = true;
        self.drain_wakes::<String>(ready, |publication| {
            if publication.is_empty() {
                return;
            }
            output.push_str(if first { r#","woken":["# } else { "," });
            first = false;
            output.push_str(&publication);
        })?;
        if !first {
            output.push(']');
        }
        Ok(!first)
    }

    /// Drain only members the coordinator woke, in the order of the triggering effects.
    pub(super) fn drain_wakes<R: Replies + Default>(
        &mut self,
        ready: &mut Vec<MemberId>,
        mut collect: impl FnMut(R),
    ) -> Result<(), ManagedFault> {
        loop {
            ready.extend(self.0.activate_model_inputs(None)?);
            ready.append(&mut self.0.newly_ready);
            let mut publication = R::default();
            if let Some((member, effect, released, stamp)) = self.0.setup_wakes.pop_front() {
                ready.extend(self.wake_setup((member, effect), (released, stamp), &mut publication)?);
            } else if let Some((member, request, stamp)) = self.0.pending_wakes.pop_front() {
                ready.extend(self.wake_wait((member, request, stamp), &mut publication)?);
            } else if let Some(stamp) = self.0.adjourned() {
                ready.extend(self.end_meeting(stamp, &mut publication)?);
            } else {
                break;
            }
            ready.append(&mut self.0.newly_ready);
            collect(publication);
        }
        Ok(())
    }

    fn apply_command(
        &mut self,
        command: Command,
        output: &mut impl Replies,
        pending: Option<&mut Vec<(MemberId, WorkerTerminal, Stamp)>>,
    ) -> Result<Vec<MemberId>, ManagedFault> {
        let member = command.member();
        if matches!(command, Command::Stale { .. }) {
            output.failure(member, WireFault::Run(Fault::CompletionOrder))?;
            return Ok(Vec::new());
        }
        if let Command::Observe { delivered, .. } = command {
            return self.observe_run(member, delivered);
        }
        if let Command::FailStart { input, .. } = command {
            return self.reject_start(member, input);
        }
        if let Command::Detach { stamp, transfer, .. } = command {
            self.0.release_member(member, &stamp, transfer)?;
            return Ok(Vec::new());
        }
        if let Command::WaitTimer { input, .. } = command {
            return self.resume_wait_effect(member, input, output);
        }
        if let Command::CloseReceipt { input, .. } = command {
            if self.0.finish_dismissal(input.cancellation, &input.stamp)? {
                return self.end_meeting(input.stamp, output);
            }
            let (effect, result) = self.0.settle_model_close(member, input.cancellation, &input.stamp)?;
            return self.complete_local_effect(member, (effect, result, input.stamp), output);
        }
        if let Command::RedirectReceipt { input, .. } = command {
            let ready = self.0.resume_worker_redirect(input.receipt, &input.stamp)?;
            output.idle(member, None)?;
            return Ok(ready);
        }
        let mut session = self
            .0
            .sessions
            .remove(&member)
            .ok_or(WireFault::Run(Fault::CompletionOrder))?;
        if let Command::Refused { fault, .. } = command {
            let refused = output.refuse((member, &mut session), fault);
            self.0.sessions.insert(member, session);
            return Ok(refused.map(|()| Vec::new())?);
        }
        let publication = self.apply_member(command, &mut session, output);
        self.0.sessions.insert(member, session);
        let mut terminal = publication?;
        if member != MemberId::LEAD
            && self.0.managed.is_some()
            && let Some(pending) = pending
            && let Some((outcome, stamp)) = terminal.take()
        {
            pending.push((member, outcome, stamp));
            return Ok(Vec::new());
        }
        self.settle_command(member, terminal)
    }

    fn resume_wait_effect(
        &mut self,
        member: MemberId,
        timer: Timer,
        output: &mut impl Replies,
    ) -> Result<Vec<MemberId>, ManagedFault> {
        if let Some(tick) = self.0.tick_meeting(member, &timer)? {
            match tick {
                Tick::Waits(remaining) => output.idle(member, remaining)?,
                Tick::Dismisses(waiting) => output.park(member, waiting)?,
            }
            return Ok(Vec::new());
        }
        let (request, end) = if timer.interrupted {
            (self.0.waits.interrupt(member, timer.effect), WaitEnd::Interrupted)
        } else {
            (
                self.0.waits.expire(member, timer.effect, timer.stamp.monotonic_ms),
                WaitEnd::TimedOut,
            )
        };
        let Some(request) = request else {
            let remaining = self.0.waits.remaining(member, timer.effect, timer.stamp.monotonic_ms);
            output.idle(member, remaining)?;
            return Ok(Vec::new());
        };
        self.finish_wait(member, (request, timer.stamp, end), output)
    }

    fn cancel_member_work(
        &mut self,
        member: MemberId,
        session: &JsonSession,
        stamp: &Stamp,
    ) -> Result<(), ManagedFault> {
        if let Some(wait) = self.0.waits.cancel(member) {
            self.0.abandon_wait(member, wait);
        }
        if let Some(active) = &session.active
            && let [crate::run_engine::protocol::Pending::ExecuteTool(id, _)] = active.run.pending.as_slice()
        {
            self.0.abort_preparation((member, *id), stamp)?;
        }
        Ok(())
    }

    fn member_opening(&mut self, command: &Command, session: &mut JsonSession) -> Result<Option<Stamp>, ManagedFault> {
        let Command::Start { member, input } = command else {
            return Ok(None);
        };
        if let (Some(owner), Some(tools)) = (&mut self.0.managed, &input.caller_tools) {
            owner.install_caller_tools(*member, session, tools)?;
        }
        Ok(Some(input.stamp.clone()))
    }

    fn apply_member(
        &mut self,
        command: Command,
        session: &mut JsonSession,
        output: &mut impl Replies,
    ) -> Result<Option<(WorkerTerminal, Stamp)>, ManagedFault> {
        let member = command.member();
        let opening = self.member_opening(&command, session)?;
        let queue = opening.as_ref().and_then(|_| self.0.streams.remove(&member));
        if let Some(stamp) = &opening
            && let Some(owner) = &mut self.0.managed
        {
            if let Some(memory) = &owner.memory
                && owner.memory_allowed(member)
            {
                session.team_memory = Some(memory.summary.clone());
            }
            if let Err(error) = owner.deliver_dependencies(member, session, stamp) {
                output.failure(member, WireFault::Run(Fault::Finished))?;
                return Ok(Some((handoff_error(&error.to_string()), stamp.clone())));
            }
        }
        if let Command::Abort { input, .. } = &command {
            self.cancel_member_work(member, session, &input.stamp)?;
        }
        if member == MemberId::LEAD
            && let Some(deep) = session.active.as_mut().and_then(|active| active.run.deep.as_mut())
        {
            deep.set_waiting_for_workers(
                self.0
                    .managed
                    .as_ref()
                    .is_some_and(super::coordinator::Coordinator::waiting_for_workers),
            );
        }
        if session.admitting()
            || (opening.is_some() && session.lifecycle.is_some())
            || matches!(&command, Command::Resume {input, ..} if input.observation.is_some())
        {
            return self.admit_member(command, (session, queue), output);
        }
        let command = match self.prepare_command(session, command, output)? {
            Some(command) => command,
            None => return Ok(None),
        };
        self.0.expect_reports(member, session);
        let (step, stamp) = match command.apply(session, queue) {
            Ok(result) => result,
            Err(error) => {
                output.refuse((member, session), error)?;
                return Ok(None);
            }
        };
        let step = self.0.take_reports((member, session), step, &stamp)?;
        self.publish_member((member, session), (step, stamp, opening), output)
    }

    fn settle_command(
        &mut self,
        member: MemberId,
        terminal: Option<(WorkerTerminal, Stamp)>,
    ) -> Result<Vec<MemberId>, ManagedFault> {
        let Some((outcome, stamp)) = terminal else {
            return Ok(Vec::new());
        };
        if let Some(pending) = self.0.observations.get_mut(&member) {
            *pending = Some(outcome);
            return Ok(Vec::new());
        }
        let aborted = matches!(outcome.reason, crate::run_engine::Reason::Aborted);
        let ready = self.0.settle(member, outcome, Some(&stamp))?;
        if let Some(managed) = &mut self.0.managed {
            managed.progress_settled(member, &stamp, aborted);
        }
        Ok(ready)
    }

    fn wake_setup(
        &mut self,
        (member, effect): (MemberId, EffectId),
        (released, stamp): (Released, Stamp),
        output: &mut impl Replies,
    ) -> Result<Vec<MemberId>, ManagedFault> {
        if !self.expects_tool_completion(member, effect)? {
            if let Released::Join(request) = released {
                self.0.release_wait_reports(member, request.receipts);
            }
            return Ok(Vec::new());
        }
        let result = match released {
            Released::Complete(result) => result,
            Released::Join(request) => match self.0.register_wait(member, request, &stamp)? {
                WaitOutcome::Completed(result) => result,
                WaitOutcome::Parked(waiting) => {
                    output.park(member, waiting)?;
                    return Ok(Vec::new());
                }
            },
        };
        self.complete_local_effect(member, (effect, *result, stamp), output)
    }

    fn expects_tool_completion(&self, member: MemberId, effect: EffectId) -> Result<bool, WireFault> {
        Ok(self.session(member)?.active.as_ref().is_some_and(|run| {
            matches!(run.run.pending.as_slice(),
            [crate::run_engine::protocol::Pending::ExecuteTool(id, _)] if *id == effect)
        }))
    }

    fn wake_wait(
        &mut self,
        (member, request, stamp): (MemberId, Request, Stamp),
        output: &mut impl Replies,
    ) -> Result<Vec<MemberId>, ManagedFault> {
        if self.expects_tool_completion(member, request.effect)? {
            self.finish_wait(member, (request, stamp, WaitEnd::Settled), output)
        } else {
            self.0.release_wait_reports(member, request.receipts);
            Ok(Vec::new())
        }
    }

    fn finish_wait(
        &mut self,
        member: MemberId,
        (request, stamp, end): (Request, Stamp, WaitEnd),
        output: &mut impl Replies,
    ) -> Result<Vec<MemberId>, ManagedFault> {
        let id = request.effect;
        let result = self.0.wait_result(member, request, (end, stamp.monotonic_ms))?;
        self.complete_local_effect(member, (id, result, stamp), output)
    }

    /// Let the lead go on after it met its members.
    fn end_meeting(&mut self, stamp: Stamp, output: &mut impl Replies) -> Result<Vec<MemberId>, ManagedFault> {
        let member = MemberId::LEAD;
        let mut session = self
            .0
            .sessions
            .remove(&member)
            .ok_or(WireFault::Run(Fault::CompletionOrder))?;
        let publication = self
            .0
            .leave_meeting(&mut session, &stamp)
            .and_then(|step| self.publish_member((member, &mut session), (step, stamp, None), output));
        self.0.sessions.insert(member, session);
        self.settle_command(member, publication?)
    }

    fn complete_local_effect(
        &mut self,
        member: MemberId,
        (id, result, stamp): (EffectId, crate::run_engine::ToolOutcome, Stamp),
        output: &mut impl Replies,
    ) -> Result<Vec<MemberId>, ManagedFault> {
        let mut session = self
            .0
            .sessions
            .remove(&member)
            .ok_or(WireFault::Run(Fault::CompletionOrder))?;
        let publication = self
            .0
            .resolve_local((member, &mut session), (id, Box::new(result)), &stamp)
            .and_then(|step| self.publish_member((member, &mut session), (step, stamp, None), output));
        self.0.sessions.insert(member, session);
        self.settle_command(member, publication?)
    }
}

#[cfg(test)]
mod typed_tests;
