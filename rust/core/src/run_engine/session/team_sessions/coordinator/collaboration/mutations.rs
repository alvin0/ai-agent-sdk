//! A task change is private until the registered hook wave permits the commit.
use super::{Item, ManagedFault, MemberId, Stamp, TeamRun, Value, json, unavailable};
use crate::run_engine::agent::{HookData, HookInput, HookTask};
use crate::run_engine::lifecycle_hooks::{
    Event,
    dispatch::{Registry, Reply, Wave},
};
use crate::team::board::{CollaborationTaskView, Prepared};
use std::sync::Arc;

pub(super) struct Pending {
    registry: Arc<Registry>,
    wave: Wave,
    change: Change,
}

struct Change {
    member: MemberId,
    action: String,
    prepared: Prepared,
    stamp: Stamp,
}

type ResultPacket = Result<Result<Decision, Value>, ManagedFault>;

pub(in crate::run_engine::session::team_sessions) enum Decision {
    Applied(CollaborationTaskView),
    Consult {
        wave: Wave,
        member: MemberId,
        input: Box<HookInput>,
    },
    Discarded,
}
fn task_payload(input: HookInput) -> Value {
    let mut payload = json!(input.data());
    if let Some(fields) = payload.as_object_mut() {
        fields.shift_remove("hookEventName");
        if let Some(id) = input.run_id {
            fields.insert("runId".into(), json!(id));
            fields.insert("turn".into(), json!(input.turn));
            fields.insert("step".into(), json!(input.step));
        }
    }
    payload
}

impl Decision {
    pub(super) fn wire(self) -> Value {
        match self {
            Self::Applied(view) => json!(view),
            Self::Discarded => Value::Null,
            Self::Consult { wave, member, input } => {
                let payload = task_payload(*input);
                json!({"wave":wave,"payload":payload,"member":member})
            }
        }
    }
}

impl TeamRun {
    pub(in crate::run_engine::session::team_sessions) fn request_change(
        &mut self,
        member: MemberId,
        (create, input): (bool, &Value),
        stamp: &Stamp,
    ) -> ResultPacket {
        let event = if create {
            Event::TaskCreated
        } else if input.get("action").and_then(Value::as_str) == Some("complete") {
            Event::TaskCompleted
        } else {
            return self.change_task(member, (create, input), stamp);
        };
        let Some((registry, wave)) = self
            .sessions
            .get(&member)
            .and_then(|session| session.lifecycle.as_ref())
            .and_then(|host| {
                host.registry
                    .wave(event, None)
                    .map(|wave| (Arc::clone(&host.registry), wave))
            })
        else {
            return self.change_task(member, (create, input), stamp);
        };
        let change = match self.prepare_change(member, (create, input), stamp)? {
            Ok(change) => change,
            Err(error) => return Ok(Err(error)),
        };
        let task = &change.prepared.result.task;
        let fields = HookTask {
            task_id: task.id.clone(),
            subject: task.title.clone(),
            assignee: task.owner.clone(),
        };
        let mut input = HookInput::new(if create {
            HookData::TaskCreated {
                task: fields,
                description: Some(task.notes.clone()),
            }
        } else {
            HookData::TaskCompleted { task: fields }
        });
        if let Some(active) = self.sessions.get(&member).and_then(|s| s.active.as_ref()) {
            input.run_id = Some(active.run_id.to_string());
            input.turn = Some(active.run.config.turn);
            input.step = Some(active.run.steps);
        }
        let reply = Decision::Consult {
            wave: wave.clone(),
            member,
            input: Box::new(input),
        };
        self.managed
            .as_mut()
            .and_then(|owner| owner.collaboration.as_mut())
            .ok_or_else(unavailable)?
            .pending = Some(Pending { registry, wave, change });
        Ok(Ok(reply))
    }

    pub(in crate::run_engine::session::team_sessions) fn settle_change(
        &mut self,
        reply: Option<Reply>,
    ) -> ResultPacket {
        let shared = self
            .managed
            .as_mut()
            .and_then(|owner| owner.collaboration.as_mut())
            .ok_or_else(unavailable)?;
        let Pending { registry, wave, change } = shared.pending.take().ok_or_else(unavailable)?;
        let Some(reply) = reply else {
            shared.board.discard();
            return Ok(Ok(Decision::Discarded));
        };
        let (result, _) = registry.settle(wave, reply).map_err(|_| unavailable())?;
        if let Some(reason) = result.task_stop() {
            shared.board.discard();
            return Ok(Err(
                json!({"name":"LifecycleHookStop","code":"LIFECYCLE_HOOK_STOP","message":reason}),
            ));
        }
        if let Some(reason) = result.task_block() {
            shared.board.discard();
            return Ok(Err(
                json!({"name":"AgentSdkError","code":"LIFECYCLE_TASK_BLOCKED","message":reason}),
            ));
        }
        self.commit_change(change)
    }

    pub(super) fn change_task(
        &mut self,
        member: MemberId,
        (create, input): (bool, &Value),
        stamp: &Stamp,
    ) -> ResultPacket {
        match self.prepare_change(member, (create, input), stamp)? {
            Ok(change) => self.commit_change(change),
            Err(error) => Ok(Err(error)),
        }
    }
    fn prepare_change(
        &mut self,
        member: MemberId,
        (create, input): (bool, &Value),
        stamp: &Stamp,
    ) -> Result<Result<Change, Value>, ManagedFault> {
        let owner = self.managed.as_mut().ok_or_else(unavailable)?;
        let actor = owner.member_name(member)?.to_owned();
        let request = json!({"create":create,"input":input,"actor":actor,"lead":owner.lead_name});
        let shared = owner.collaboration.as_mut().ok_or_else(unavailable)?;
        if shared.pending.is_some() {
            return Ok(Err(json!({"message":"A task change is in progress"})));
        }
        let board = &mut shared.board;
        let prepared = match board.prepare(&request) {
            Ok(prepared) => prepared,
            Err(error) => return Ok(Err(error)),
        };
        let action = if create {
            "create"
        } else {
            input.get("action").and_then(Value::as_str).unwrap_or_default()
        }
        .to_owned();
        Ok(Ok(Change {
            member,
            action,
            prepared,
            stamp: stamp.clone(),
        }))
    }

    fn commit_change(&mut self, change: Change) -> ResultPacket {
        let Change {
            member,
            action,
            prepared,
            stamp,
            ..
        } = change;
        let stamp = &stamp;
        let owner = self.managed.as_mut().ok_or_else(unavailable)?;
        let actor = owner.member_name(member)?.to_owned();
        let board = &mut owner.collaboration.as_mut().ok_or_else(unavailable)?.board;
        let before = board.apply("snapshot", &Value::Null).map_err(|_| unavailable())?;
        board.apply("commit", &Value::Null).map_err(|_| unavailable())?;
        let task = &prepared.result.task;
        owner.timeline.emit_member(member, stamp, |_| {
            Some(Item::BoardOperation {
                member: actor,
                task_id: task.id.clone(),
                revision: task.revision,
                operation: action,
                status: json!(task.status).as_str()?.to_owned(),
            })
        });
        if member != MemberId::LEAD {
            owner.note_work();
        }
        let notices = owner.offer_work("changed", &json!({"before":before,"after":prepared.after}));
        self.publish_offers(notices, stamp)?;
        Ok(Ok(Decision::Applied(prepared.result)))
    }
}
