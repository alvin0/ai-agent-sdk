//! Consume effects a managed member can complete without leaving Rust.
use super::{
    JsonSession, ManagedFault, MemberId, TeamRun,
    controls::{self, LocalResult},
    coordinator::Coordinator,
    wait_tools::WaitEnd,
    waits::Request,
    worker_setup::barriers::Caller,
};
use crate::run_engine::{
    Completion, Effect, Fault, Reason, Step,
    event_queue::Delivery,
    protocol::EffectId,
    session::{Active, Stamp, history::commit_history, publication::span_facts},
    session_stream::TurnEnd,
    wire::WireFault,
};

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Waiting {
    route: &'static str,
    #[serde(skip)]
    pub(super) task: Option<Box<super::resident::TaskControl>>,
    pub(super) effect: EffectId,
    pub(super) delay_ms: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) memory: Option<Box<super::coordinator::memory::Command>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) cancellation: Option<super::coordinator::closing::Cancel>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) dismissal: Option<Dismissal>,
}

/// Members that the host cancels together.
#[derive(serde::Serialize)]
pub(super) struct Dismissal {
    pub(super) cancellation: super::coordinator::closing::CancellationId,
    pub(super) targets: Vec<MemberId>,
}

impl Waiting {
    fn setup(effect: EffectId) -> Self {
        Self::listen(effect, None)
    }

    pub(super) fn listen(effect: EffectId, delay_ms: Option<f64>) -> Self {
        Self {
            route: "listen",
            task: None,
            effect,
            delay_ms,
            memory: None,
            cancellation: None,
            dismissal: None,
        }
    }

    pub(super) fn dismiss(effect: EffectId, dismissal: Dismissal) -> Self {
        Self {
            route: "dismiss",
            dismissal: Some(dismissal),
            ..Self::setup(effect)
        }
    }

    pub(super) fn cancel(effect: EffectId, command: super::coordinator::closing::Cancel) -> Self {
        Self {
            route: "cancel",
            cancellation: Some(command),
            ..Self::setup(effect)
        }
    }
}

pub(super) struct Drive {
    pub(super) step: Step,
    pub(super) opening: bool,
    pub(super) delivery: Delivery,
    pub(super) waiting: Option<Waiting>,
}

pub(super) enum WaitOutcome {
    Completed(Box<crate::run_engine::ToolOutcome>),
    Parked(Waiting),
}

fn parked(mut step: Step, (opening, delivery): (bool, Delivery), waiting: Waiting) -> Drive {
    step.events.clear();
    step.maintenance.clear();
    Drive {
        step,
        opening,
        delivery,
        waiting: Some(waiting),
    }
}

impl TeamRun {
    pub(super) fn register_wait(
        &mut self,
        member: MemberId,
        request: Request,
        timestamp: &Stamp,
    ) -> Result<WaitOutcome, ManagedFault> {
        use super::waits::Fault as WaitFault;

        let waiting = Waiting::listen(
            request.effect,
            request.expires_at.map(|deadline| deadline - timestamp.monotonic_ms),
        );
        let managed = self.managed.as_ref().ok_or(WireFault::Run(Fault::InvalidConfig))?;
        let state = match self.waits.park(
            member,
            request,
            (|target| managed.pending(target), &self.direct_controls),
        ) {
            Ok(Some(request)) => WaitOutcome::Completed(Box::new(self.wait_result(
                member,
                request,
                (WaitEnd::Settled, timestamp.monotonic_ms),
            )?)),
            Ok(None) => WaitOutcome::Parked(waiting),
            Err(WaitFault::Cycle) => WaitOutcome::Completed(Box::new(controls::failure(
                "TOOL_FAILED",
                "wait_agents would create a coordination cycle".into(),
            ))),
            Err(WaitFault::AlreadyWaiting | WaitFault::DuplicateTarget) => {
                return Err(WireFault::Run(Fault::CompletionOrder).into());
            }
        };
        Ok(state)
    }

    fn application_wait(
        &self,
        (member, id): (MemberId, EffectId),
        (tool, args): (crate::team::managed_catalog::Tool, &mut String),
        timestamp: &Stamp,
    ) -> Option<Waiting> {
        use crate::team::managed_catalog::Tool;
        let owner = self.managed.as_ref()?;
        let mut wait = Waiting::setup(id);
        if matches!(tool, Tool::TaskCreate | Tool::TaskUpdate)
            && owner.collaboration.as_ref().is_some_and(|shared| shared.resident)
        {
            wait.task = Some(Box::new(super::resident::TaskControl::new(
                id,
                tool,
                std::mem::take(args),
                timestamp.clone(),
            )));
            return Some(wait);
        }
        let durable = if tool.is_board() {
            owner.forum.as_ref()?.durable()
        } else {
            tool == Tool::MemoryNote && owner.memory.as_ref()?.durable()
        };
        durable.then(|| {
            wait.route = "persist";
            wait.memory = Some(Box::new(super::coordinator::memory::Command::Tool {
                member,
                tool,
                arguments: Some(std::mem::take(args)),
                at: timestamp.at.clone(),
            }));
            wait
        })
    }

    fn run_control(
        &mut self,
        (member, session): (MemberId, &mut JsonSession),
        (id, tool, arguments): (EffectId, crate::team::managed_catalog::Tool, &str),
        timestamp: &Stamp,
    ) -> Result<WaitOutcome, ManagedFault> {
        let caller = Caller::Managed(member, id);
        let result = controls::perform(self, (caller, session), (tool, arguments, false), timestamp)?;
        self.take_own_notices(session);
        self.tell_caller(session, timestamp)?;
        Ok(match result {
            LocalResult::Complete(result) if tool.is_memory() => WaitOutcome::Completed(result),
            LocalResult::Complete(result) => WaitOutcome::Completed(controls::for_model(result)),
            LocalResult::Park(request) => self.register_wait(member, request, timestamp)?,
            LocalResult::Prepare(spawn) => {
                self.register_worker_setup(caller, spawn)?;
                WaitOutcome::Parked(Waiting::setup(id))
            }
            LocalResult::Sending => WaitOutcome::Parked(Waiting::listen(id, None)),
            LocalResult::Cancel(command) => WaitOutcome::Parked(Waiting::cancel(id, command)),
        })
    }

    pub(super) fn drive_local(
        &mut self,
        (member, session): (MemberId, &mut JsonSession),
        mut step: Step,
        (timestamp, mut opening): (&Stamp, bool),
    ) -> Result<Drive, ManagedFault> {
        let mut delivery = Delivery::default();
        while let [Effect::ExecuteTool { id, call, .. }] = step.effects.as_slice() {
            let Some(tool) = session
                .tool_catalog
                .get(&call.tool_name)
                .and_then(|entry| entry.control)
            else {
                break;
            };
            let id = *id;
            let active = session.active.as_mut().ok_or(WireFault::Run(Fault::Finished))?;
            commit_history(&mut session.log, active, &mut step)?;
            if step.done.is_some() {
                break;
            }
            let Some(sent) = publish_prefix(active, &mut step, timestamp)? else {
                break;
            };
            delivery = delivery.then(sent);
            opening = false;
            let Some(Effect::ExecuteTool { mut call, .. }) = step.effects.pop() else {
                return Err(WireFault::Run(Fault::CompletionKind).into());
            };
            if let Some(wait) = self.application_wait((member, id), (tool, &mut call.raw_arguments), timestamp) {
                return Ok(parked(step, (opening, delivery), wait));
            }
            let result = match self.run_control((member, session), (id, tool, &call.raw_arguments), timestamp)? {
                WaitOutcome::Completed(result) => result,
                WaitOutcome::Parked(waiting) => return Ok(parked(step, (opening, delivery), waiting)),
            };
            step = self.resolve_local((member, session), (id, result), timestamp)?;
        }
        if member == MemberId::LEAD
            && let Some(waiting) = self.hold_lead(session, timestamp)?
        {
            let active = session.active.as_mut().ok_or(WireFault::Run(Fault::Finished))?;
            commit_history(&mut session.log, active, &mut step)?;
            if let Some(sent) = publish_prefix(active, &mut step, timestamp)? {
                return Ok(parked(step, (false, delivery.then(sent)), waiting));
            }
        }
        Ok(Drive {
            step,
            opening,
            delivery,
            waiting: None,
        })
    }
}

impl TeamRun {
    pub(super) fn resolve_local(
        &mut self,
        (member, session): (MemberId, &mut JsonSession),
        (id, result): (EffectId, Box<crate::run_engine::ToolOutcome>),
        stamp: &Stamp,
    ) -> Result<Step, ManagedFault> {
        self.expect_reports(member, session);
        let active = session.active.as_mut().ok_or(WireFault::Run(Fault::Finished))?;
        let receipt = Completion::Tool { id, result };
        let step = active.run.resume(vec![receipt]).map_err(WireFault::Run)?;
        self.take_reports((member, session), step, stamp)
    }

    /// Reports of workers wait for a lead that runs. It takes them at the doors of its run.
    pub(super) fn expect_reports(&mut self, member: MemberId, session: &mut JsonSession) {
        let Some((managed, active)) = self.managed.as_mut().zip(session.active.as_mut()) else {
            return;
        };
        // A call can disclose tools to the calls after it in the same reply.
        active.run.team_controls = managed.offered_controls(member);
        if member == MemberId::LEAD {
            managed.pace_reports(active.run.awaits_slow_tool());
            active
                .run
                .expect_team_input(managed.has_reports_for_running_lead(), managed.meets());
        }
    }

    pub(super) fn take_reports(
        &mut self,
        (member, session): (MemberId, &mut JsonSession),
        mut step: Step,
        stamp: &Stamp,
    ) -> Result<Step, ManagedFault> {
        let Some(active) = session.active.as_mut().filter(|_| member == MemberId::LEAD) else {
            return Ok(step);
        };
        let stopped = active.run.takes_team_input();
        let ending = active.run.ending_door();
        // A hook that proposes messages sees the ones from before the reports.
        let hooked = matches!(step.effects.as_slice(), [Effect::BeforeStep { .. }]);
        if let Some(managed) = self.managed.as_mut().filter(|_| stopped || hooked) {
            if ending.is_some_and(|continues| managed.awaits_members(continues)) {
                return Ok(step);
            }
            let adjourns = ending == Some(true) && managed.meeting_has_news();
            // The host can send a report only while the lead stands at a door.
            let sends = stopped || !managed.sends_through_host();
            let reports = sends && !managed.holds_lead() && managed.has_reports_for_running_lead();
            if adjourns || reports {
                commit_history(&mut session.log, active, &mut step)?;
            }
            if adjourns {
                managed.adjourn(session)?;
            }
            if reports {
                managed.deliver_next_notice(session, Some(stamp))?;
            }
        }
        let held = self.managed.as_ref().is_some_and(Coordinator::holds_lead);
        if stopped
            && !held
            && let Some(active) = &mut session.active
        {
            return Ok(active.run.leave_door(step).map_err(WireFault::Run)?);
        }
        Ok(step)
    }
}

fn publish_prefix(active: &mut Active, step: &mut Step, stamp: &Stamp) -> Result<Option<Delivery>, WireFault> {
    let Some(stream) = &active.stream else {
        return Ok(Some(Delivery::default()));
    };
    match stream.send(
        (&step.maintenance, &step.events),
        (active.run.opened.events, TurnEnd::Open),
        &span_facts(step, (&stamp.at, &step.events)),
    ) {
        Ok(sent) => Ok(Some(sent)),
        Err(WireFault::Run(Fault::EventBufferOverflow)) => {
            active.run.finish(step, Reason::EventBufferOverflow);
            step.effects.clear();
            Ok(None)
        }
        Err(error) => Err(error),
    }
}
