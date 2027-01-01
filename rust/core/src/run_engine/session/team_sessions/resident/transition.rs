//! Typed entrance to the coordinator's validated batch protocol.
use super::super::{
    Generation, JsonSession,
    commands::codec::{Closed, Command, Incoming, Redirected, Timer},
};
use super::{
    Batch, Cancellation, Error, Member, MemberId, Pause, Team,
    batch::{Kind, Output},
};
use crate::run_engine::{
    RunEvents, WireFault,
    session::{
        AbortStep, Start,
        agent::{CallTiming, Definition, Maintenance, Moment, Receipts, RequestTemplate, RunInput, ToolSchema},
    },
};
use std::sync::Arc;

struct IncomingCommand(Member, Command);

impl Incoming for IncomingCommand {
    fn member(&self) -> MemberId {
        self.0.0
    }
    fn generation(&self) -> Option<Generation> {
        Some(self.0.1)
    }
    fn decode(self, _: &JsonSession) -> Result<Command, WireFault> {
        Ok(self.1)
    }
}

use crate::run_engine::agent::programs::ProgramSession;

impl Team {
    /// Hold finished background hook replies for this member's next projection, even between turns.
    /// Stale handles are rejected. An empty batch adds nothing.
    pub fn submit_background(
        &mut self,
        member: Member,
        answers: Vec<crate::run_engine::agent::HookReply>,
    ) -> Result<(), Error> {
        self.check(member)?;
        self.state.session_mut(member.0)?.submit_background(answers);
        Ok(())
    }

    /// Borrow the current worker's child continuation. Stale handles are rejected.
    pub fn program_session(&mut self, member: Member) -> Result<ProgramSession<'_>, Error> {
        self.check(member)?;
        Ok(ProgramSession(self.state.session_mut(member.0)?))
    }

    /// Start an invocation with the member's program grants projected onto its current role.
    /// Without a new prompt, the committed inbox supplies the input.
    pub fn start_member(
        &mut self,
        member: Member,
        input: RunInput,
        (prompt, base): (bool, &Definition),
    ) -> Result<Batch, Error> {
        self.check(member)?;
        let programs = if base.programs.is_empty() {
            None
        } else {
            let mut definition = base.clone();
            self.project(member, &mut definition, Vec::new())?;
            definition.program_config()?
        };
        self.open_turn(member, input, (prompt, programs))
    }

    /// Borrow the selected member's maintenance continuation without transferring its inbox.
    pub fn maintenance(&mut self, member: Member) -> Result<Maintenance<'_>, Error> {
        self.check(member)?;
        let entry = self
            .entries
            .get_mut(&member.0)
            .ok_or_else(|| Error::host("missing member"))?;
        let (session, owner) = self.state.summary_scope(member.0)?;
        Ok(Maintenance::new(session, &mut entry.boundary, Some(owner)))
    }

    fn abort_work(
        &mut self,
        member: Member,
        (now, reason): (Moment, String),
        work: (Option<CallTiming>, bool),
    ) -> Result<AbortStep, Error> {
        self.check(member)?;
        let (_, timing) = self
            .state
            .session_mut(member.0)?
            .interrupt_summary(work.0, &now, &reason)?;
        Ok(AbortStep::typed(now, reason, (timing, work.1)))
    }

    /// Prepare the model view with the tool surface offered on this step.
    pub fn template(
        &self,
        member: Member,
        base: &Definition,
        tools: Vec<ToolSchema>,
    ) -> Result<RequestTemplate, Error> {
        self.check(member)?;
        let mut definition = base.clone();
        if let Some(board) = &self.state.0.managed
            && !self.custom_definition(member)
        {
            board.specialize(member.0, &mut definition.instructions);
        }
        self.project(member, &mut definition, tools)?;
        let id = self
            .state
            .0
            .managed
            .as_ref()
            .and_then(|board| board.conversation(member.0))
            .ok_or_else(|| Error::host("missing member conversation"))?;
        let mut template = RequestTemplate::new(Arc::new(definition))?;
        template.session_id = Some(id.to_owned());
        Ok(template)
    }

    /// Time left for one member invocation. An automatic answer includes the wait for
    /// the running lead. Deadlines are disabled by default.
    pub fn run_timeout(
        &mut self,
        member: Member,
        observer: super::TeamObserver,
        now: Moment,
    ) -> Option<std::time::Duration> {
        if member != Member::lead() || observer != super::TeamObserver::Agent {
            return self.worker_timeout(member);
        }
        let owner = self.state.0.managed.as_mut()?;
        owner
            .wake_budget(MemberId::LEAD, Some(&now.into()))
            .map(|ms| std::time::Duration::from_millis(u64::from(ms)))
    }

    /// Time the host should allow for a worker, in addition to its session deadline.
    pub fn worker_timeout(&self, member: Member) -> Option<std::time::Duration> {
        if member == Member::lead() {
            return None;
        }
        self.state
            .0
            .managed
            .as_ref()?
            .run_limit(member.0)
            .map(|ms| std::time::Duration::from_millis(u64::from(ms)))
    }

    /// Start the lead with its prompt, or consume a worker's committed inbox.
    pub fn start(&mut self, member: Member, input: RunInput) -> Result<Batch, Error> {
        self.open_turn(member, input, (true, None))
    }

    /// Wake the lead without inserting a prompt. A busy lead keeps its current run.
    /// Returns true when the host must start a run from the committed inbox.
    pub fn request_lead_wake(&mut self, reason: super::TeamWakeReason, now: Moment) -> Result<bool, Error> {
        self.state.note_lead_wake(reason, &now.into())?;
        let lead = self.state.session(MemberId::LEAD)?;
        super::lead_wake_ready(
            lead.has_unanswered_input(),
            || Ok(false),
            || Ok(lead.active.is_some() || self.join.waiting.is_some()),
        )
    }

    /// Start a lead or worker from input already delivered by the team.
    pub fn start_inbox(&mut self, member: Member, input: RunInput) -> Result<Batch, Error> {
        self.open_turn(member, input, (false, None))
    }

    fn open_turn(
        &mut self,
        member: Member,
        input: RunInput,
        (prompt, programs): (bool, Option<crate::run_engine::program::Config>),
    ) -> Result<Batch, Error> {
        self.check(member)?;
        let session = self.state.session(member.0)?;
        session.check_admission()?;
        let has_lifecycle = session.lifecycle.is_some();
        if let Some(entry) = self.entries.get_mut(&member.0) {
            entry.boundary = session.history.len();
        }
        if input.stream {
            self.state.0.streams.insert(member.0, RunEvents::typed());
        }
        let lifecycle = if has_lifecycle {
            let id = self
                .state
                .0
                .managed
                .as_ref()
                .and_then(|owner| owner.conversation(member.0))
                .ok_or_else(|| Error::host("missing member conversation"))?;
            let source = if let Some(worker) = self.configured.get(&member.0) {
                &worker.source
            } else if member == Member::lead() {
                &self.hook_sources.0
            } else {
                &self.hook_sources.1
            };
            Some(crate::run_engine::session::lifecycle::Identity::typed(
                id.to_owned(),
                source.clone(),
            ))
        } else {
            None
        };
        let settings = if let Some(worker) = self.configured.get(&member.0) {
            worker.settings
        } else if member == Member::lead() {
            self.lead_settings
        } else {
            self.worker_settings
        };
        let mut start = Start::typed(input, None, settings);
        start.lifecycle = lifecycle;
        start.programs = programs;
        if member == Member::lead() && self.join.wake.is_none() {
            self.state.reserve_lead()?;
        }
        if !prompt || member != Member::lead() || self.join.wake.is_some() {
            start.input = None;
        }
        self.step(
            member,
            Command::Start {
                member: member.0,
                input: start,
            },
        )
    }

    /// Commit one ordered group of completed host effects.
    pub fn resume(&mut self, member: Member, receipts: Receipts) -> Result<Batch, Error> {
        self.check(member)?;
        let input = match self.state.0.sessions.get_mut(&member.0) {
            Some(session) => session.typed_input(receipts)?,
            None => receipts.into(),
        };
        self.step(
            member,
            Command::Resume {
                member: member.0,
                input,
            },
        )
    }

    /// A worker timer expired. Its terminal status is decided by the coordinator.
    pub fn expire(&mut self, member: Member, now: Moment, work: (Option<CallTiming>, bool)) -> Result<Batch, Error> {
        let mut input = self.abort_work(member, (now, super::WORKER_TIMEOUT_TEXT.into()), work)?;
        input.code = Some(super::WORKER_TIMEOUT_CODE.into());
        if member == Member::lead() && self.join.wake.is_some() {
            self.join.previous.record(true, None);
        }
        self.step(
            member,
            Command::Abort {
                member: member.0,
                input,
            },
        )
    }

    /// Cancel the current run, including a pending model or wait.
    pub fn interrupt(
        &mut self,
        member: Member,
        (now, reason): (Moment, String),
        work: (Option<CallTiming>, bool),
    ) -> Result<Batch, Error> {
        if member == Member::lead()
            && let Some(mut end) = self.join.waiting.take()
        {
            end.packet = Err(Error::Cancelled { reason });
            let mut batch = Batch::default();
            batch.finish_lead(
                end,
                self.cancel_delegation(&now.into(), crate::team::coordination::join::Cause::Abort)?,
            );
            return Ok(batch);
        }
        let input = self.abort_work(member, (now, reason.clone()), work)?;
        let mut batch = self.step(
            member,
            Command::Abort {
                member: member.0,
                input,
            },
        )?;
        for cancellation in &mut batch.cancellations {
            if let Kind::Lead(dispatch) = &mut cancellation.kind
                && let Ok(packet) = &mut dispatch.packet
            {
                packet.cancelled(reason.clone());
            }
        }
        for dispatch in &mut batch.dispatches {
            if dispatch.member == member
                && let Ok(packet) = &mut dispatch.packet
            {
                packet.cancelled(reason.clone());
            }
        }
        Ok(batch)
    }

    /// Advance a pending timer using the current host clock.
    pub fn tick(&mut self, member: Member, wait: Pause, now: Moment) -> Result<Batch, Error> {
        let input = Timer {
            effect: wait
                .effect
                .ok_or(WireFault::Run(crate::run_engine::Fault::CompletionOrder))?,
            stamp: now.into(),
            interrupted: wait.steering.is_some_and(|stop| stop.reason().is_some()),
        };
        self.step(
            member,
            Command::WaitTimer {
                member: member.0,
                input,
            },
        )
    }

    /// Notify the coordinator that a requested cancellation completed.
    pub fn acknowledge(&mut self, cancellation: Cancellation, now: Moment) -> Result<Batch, Error> {
        let stamp = now.into();
        match cancellation.kind {
            Kind::Lead(dispatch) => {
                let ready = self.state.cancelled_lead(&stamp)?;
                let mut batch = self.finish(Output::default(), ready)?;
                batch.dispatches.push(*dispatch);
                Ok(batch)
            }
            Kind::Close(caller, cancellation) => {
                let input = Closed { cancellation, stamp };
                self.step(
                    caller,
                    Command::CloseReceipt {
                        member: caller.0,
                        input,
                    },
                )
            }
            Kind::Redirect(receipt) => {
                let member = receipt.member;
                let input = Redirected { receipt, stamp };
                self.step(self.current(member), Command::RedirectReceipt { member, input })
            }
        }
    }

    fn step(&mut self, member: Member, command: Command) -> Result<Batch, Error> {
        let mut output = Output::default();
        if let Command::WaitTimer { input, .. } = &command {
            output.timer = Some(input.effect);
        }
        let stamp = match &command {
            Command::Start { input, .. } => &input.stamp,
            Command::Resume { input, .. } => &input.stamp,
            Command::Abort { input, .. } => &input.stamp,
            Command::WaitTimer { input, .. } => &input.stamp,
            Command::CloseReceipt { input, .. } => &input.stamp,
            Command::RedirectReceipt { input, .. } => &input.stamp,
            _ => return Err(Error::host("unsupported resident command")),
        }
        .clone();
        let aborted = matches!(&command, Command::Abort { .. });
        let commands = self.state.decode_commands(vec![IncomingCommand(member, command)])?;
        let ready = self.state.advance_members(commands, &mut output)?;
        let mut batch = self.finish(output, ready)?;
        // Settlement may already have admitted another task at the same address.
        // The terminal reply still belongs to the generation that produced it.
        for reply in &mut batch.dispatches {
            if reply.member.same_session(member) {
                reply.member = member;
            }
        }
        self.join_lead(&mut batch, &stamp, aborted)?;
        Ok(batch)
    }
}
