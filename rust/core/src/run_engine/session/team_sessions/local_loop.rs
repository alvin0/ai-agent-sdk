//! Consume effects a managed member can complete without leaving Rust.
use super::{
    JsonSession, ManagedFault, MemberId, TeamRun,
    controls::{self, LocalResult},
    wait_tools::WaitEnd,
    waits::Request,
};
use crate::run_engine::{
    Completion, Effect, Fault, Reason, Step,
    event_queue::Delivery,
    protocol::EffectId,
    session::{Active, Stamp, history::commit_history, publication::span_facts},
    wire::WireFault,
};

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Waiting {
    route: &'static str,
    pub(super) effect: EffectId,
    pub(super) delay_ms: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    memory: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    cancellation: Option<super::coordinator::closing::Cancel>,
}

impl Waiting {
    fn setup(effect: EffectId) -> Self {
        Self {
            route: "listen",
            effect,
            delay_ms: None,
            memory: None,
            cancellation: None,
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

        let waiting = Waiting {
            route: "listen",
            effect: request.effect,
            memory: None,
            delay_ms: request.expires_at.map(|deadline| deadline - timestamp.monotonic_ms),
            cancellation: None,
        };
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

    fn memory_wait(
        &self,
        (member, id): (MemberId, EffectId),
        (tool, args): (crate::team::managed_catalog::Tool, &str),
        timestamp: &Stamp,
    ) -> Option<Waiting> {
        let owner = self.managed.as_ref()?;
        let durable = if tool.is_board() {
            owner.forum.as_ref()?.durable()
        } else {
            owner.memory.as_ref()?.durable()
        };
        durable.then(|| {
            let mut waiting = Waiting::setup(id);
            waiting.route = "persist";
            waiting.memory = Some(serde_json::json!({
                "action":"tool","member":member,"tool":tool,
                "arguments":args,"at":timestamp.at
            }));
            waiting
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
            let Some(sent) = publish_prefix(active, &mut step, (timestamp, opening))? else {
                break;
            };
            delivery = delivery.then(sent);
            opening = false;
            let Some(Effect::ExecuteTool { call, .. }) = step.effects.pop() else {
                return Err(WireFault::Run(Fault::CompletionKind).into());
            };
            if (tool == crate::team::managed_catalog::Tool::MemoryNote || tool.is_board())
                && let Some(waiting) = self.memory_wait((member, id), (tool, &call.raw_arguments), timestamp)
            {
                return Ok(parked(step, (opening, delivery), waiting));
            }
            let result = match controls::perform(
                self,
                (member, session),
                (id, tool, &call.raw_arguments, false),
                timestamp,
            )? {
                LocalResult::Complete(result) => WaitOutcome::Completed(result),
                LocalResult::Park(request) => self.register_wait(member, request, timestamp)?,
                LocalResult::Prepare(spawn) => {
                    let owner = super::worker_setup::barriers::Caller::Managed(member, id);
                    self.register_worker_setup(owner, spawn)?;
                    WaitOutcome::Parked(Waiting::setup(id))
                }
                LocalResult::Cancel(command) => WaitOutcome::Parked(Waiting {
                    route: "cancel",
                    cancellation: Some(command),
                    ..Waiting::setup(id)
                }),
            };
            let result = match result {
                WaitOutcome::Completed(result) => result,
                WaitOutcome::Parked(waiting) => return Ok(parked(step, (opening, delivery), waiting)),
            };
            step = resolve_local(session, id, result)?;
        }
        Ok(Drive {
            step,
            opening,
            delivery,
            waiting: None,
        })
    }
}

pub(super) fn resolve_local(
    session: &mut JsonSession,
    id: EffectId,
    result: Box<crate::run_engine::ToolOutcome>,
) -> Result<Step, WireFault> {
    let active = session.active.as_mut().ok_or(WireFault::Run(Fault::Finished))?;
    let receipt = Completion::Tool { id, result };
    active.run.resume(vec![receipt]).map_err(WireFault::Run)
}

fn publish_prefix(
    active: &mut Active,
    step: &mut Step,
    (stamp, opening): (&Stamp, bool),
) -> Result<Option<Delivery>, WireFault> {
    let Some(stream) = &active.stream else {
        return Ok(Some(Delivery::default()));
    };
    match stream.send(
        (&step.maintenance, &step.events),
        (opening, None),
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
