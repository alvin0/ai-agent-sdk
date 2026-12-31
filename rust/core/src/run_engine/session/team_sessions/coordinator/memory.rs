//! Member authority, board notifications and receipts for the shared team stores.
use super::super::mailbox::{Delivery, Input};
use super::super::{JsonTeamSessions, controls};
use super::{Coordinator, ManagedFault, MemberId, Stamp, TeamRun};
use crate::team::{
    forum::Reply,
    journal::{Receipt, Step},
};
use crate::{
    run_engine::wire::{decode, encode},
    team::managed_catalog::Tool,
};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::run_engine::session::managed_request::SpawnRequest;
impl Coordinator {
    pub(in crate::run_engine::session::team_sessions) fn consolidate(
        &mut self,
        note: crate::team::memory::Note,
        at: &str,
    ) -> Result<Step, &'static str> {
        let author = self.author(MemberId::LEAD)?;
        if self.closing {
            return Err("team memory unavailable");
        }
        self.memory
            .as_mut()
            .ok_or("team memory unavailable")?
            .write_note(note, &author, at)
    }

    fn author(&self, member: MemberId) -> Result<String, &'static str> {
        Ok(if member == MemberId::LEAD {
            "/root".to_owned()
        } else {
            format!(
                "/root/{}",
                self.member_name(member).map_err(|_| "unknown memory author")?
            )
        })
    }

    pub(super) fn spawn_context(
        &self,
        request: SpawnRequest,
        role: Option<&super::super::roles::Role<'_>>,
    ) -> Result<SpawnRequest, ManagedFault> {
        let mut request = request;
        request
            .select_fork(
                self.memory.is_some(),
                role.is_none_or(super::super::roles::Role::memory),
                role.and_then(super::super::roles::Role::context),
            )
            .map_err(|message| ManagedFault::Argument {
                code: "TEAM_INVALID_FORK",
                message,
            })?;
        Ok(request)
    }
    pub(in crate::run_engine::session::team_sessions) fn memory_allowed(&self, member: MemberId) -> bool {
        self.memory.is_some() && (member == MemberId::LEAD || self.member_role(member).is_none_or(|role| role.memory()))
    }
    pub(in crate::run_engine::session::team_sessions) fn memory_tool(
        &mut self,
        member: MemberId,
        (tool, args): (Tool, &str),
        at: &str,
    ) -> Result<Step, &'static str> {
        if !self.memory_allowed(member) || self.closing {
            return Err("team memory unavailable");
        }
        let author = self.author(member)?;
        let memory = self.memory.as_mut().ok_or("team memory unavailable")?;
        match tool {
            Tool::MemoryNote => memory.note(args, &author, at),
            Tool::MemoryRead => memory.read(args).map(Step::Ready),
            _ => Err("invalid team memory tool"),
        }
    }
}

#[derive(Deserialize, serde::Serialize)]
#[serde(tag = "action", rename_all = "camelCase", deny_unknown_fields)]
pub(in crate::run_engine::session::team_sessions) enum Command {
    Open,
    #[serde(skip)]
    Note {
        note: crate::team::memory::Note,
        at: String,
    },
    Tool {
        member: MemberId,
        tool: Tool,
        arguments: Option<String>,
        at: String,
    },
    #[serde(skip)]
    Journal {
        id: u32,
        result: Receipt,
    },
    Receipt {
        id: u32,
        result: Value,
        #[serde(default)]
        board: bool,
    },
    Snapshot,
}

impl Coordinator {
    fn board_open(&mut self) -> Result<Step, &'static str> {
        self.forum
            .as_mut()
            .map_or(Ok(Value::Null), |b| b.load())
            .map(Step::Ready)
    }
    fn open_stores(&mut self) -> Result<Step, &'static str> {
        if let Some(memory) = self.memory.as_mut()
            && let step @ Step::Call { .. } = memory.load()?
        {
            return Ok(step);
        }
        self.board_open()
    }
    fn apply_memory(&mut self, id: u32, result: Receipt) -> Result<Step, &'static str> {
        let value = self
            .memory
            .as_mut()
            .ok_or("team memory unavailable")?
            .settle(id, result)?;
        if value.is_null() {
            self.board_open()
        } else {
            Ok(Step::Ready(value))
        }
    }
    fn target(&self, who: &str) -> Option<MemberId> {
        if who == "/root" {
            Some(MemberId::LEAD)
        } else {
            self.address(who.strip_prefix("/root/")?)
                .filter(|m| *m != MemberId::LEAD)
        }
    }
}
impl TeamRun {
    pub(in crate::run_engine::session::team_sessions) fn forum_tool(
        &mut self,
        member: MemberId,
        (tool, args): (Tool, &str),
        (at, host): (&str, bool),
    ) -> Result<Value, &'static str> {
        let owner = self.managed.as_mut().filter(|o| !o.closing).ok_or("team unavailable")?;
        if member != MemberId::LEAD {
            let worker = super::worker_id(member).map_err(|_| "unknown board member")?;
            if owner
                .members
                .status(worker)
                .is_none_or(|status| status == super::Status::Closed)
                || owner.members.is_closing(worker)
            {
                return Err("board member closed");
            }
        }
        let author = owner.author(member)?;
        let board = owner.forum.as_mut().ok_or("board unavailable")?;
        if !host && board.durable() {
            return Err("board requires a store receipt");
        }
        let reply = board.tool(&author, (tool, args), at)?;
        Ok(self.board_delivery(reply))
    }
    // A notice is a best-effort preview. Mailbox rejection cannot undo an accepted CAS.
    fn board_delivery(&mut self, reply: Reply) -> Value {
        if let Some(notice) = reply.notice
            && let Some(owner) = self.managed.as_ref()
            && let Some(sender) = owner.target(&notice.author)
        {
            let targets: Vec<_> = notice
                .recipients
                .iter()
                .filter_map(|who| owner.member_name(owner.target(who)?).ok().map(str::to_owned))
                .collect();
            let stamp = Stamp {
                at: notice.at,
                monotonic_ms: 0.,
                work: None,
            };
            for target in targets {
                let _ = self.model_local_message(
                    (sender, &target),
                    (Input::Text(notice.text.clone()), Delivery::Quiet, false),
                    &stamp,
                );
            }
        }
        reply.value
    }
    pub(in crate::run_engine::session::team_sessions) fn transact(
        &mut self,
        command: Command,
    ) -> Result<Step, &'static str> {
        let owner = self.managed.as_mut().ok_or("team unavailable")?;
        match command {
            Command::Open => owner.open_stores(),
            Command::Note { note, at } => owner.consolidate(note, &at),
            Command::Tool {
                member,
                tool,
                arguments,
                at,
            } if tool.is_board() => self
                .forum_tool(member, (tool, arguments.as_deref().unwrap_or("{}")), (&at, true))
                .map(Step::Ready),
            Command::Tool {
                member,
                tool,
                arguments,
                at,
            } => owner.memory_tool(member, (tool, arguments.as_deref().unwrap_or("{}")), &at),
            Command::Receipt {
                id,
                result,
                board: true,
            } => {
                let reply = owner.forum.as_mut().ok_or("board unavailable")?.receipt(id, result)?;
                Ok(Step::Ready(self.board_delivery(reply)))
            }
            Command::Journal { id, result } => owner.apply_memory(id, result),
            Command::Receipt {
                id,
                result,
                board: false,
            } => owner.apply_memory(id, result.into()),
            Command::Snapshot => Ok(Step::Ready(
                owner.memory.as_ref().ok_or("team memory unavailable")?.snapshot(),
            )),
        }
    }
}

impl Command {
    pub(in crate::run_engine::session::team_sessions) fn code(&self) -> &'static str {
        if matches!(self, Self::Receipt { board: true, .. }) || matches!(self,Self::Tool{tool,..} if tool.is_board()) {
            "TEAM_BOARD_FAILED"
        } else {
            "TEAM_MEMORY_FAILED"
        }
    }
}

impl JsonTeamSessions {
    /// The host serializes store calls on one promise. No lock spans a callback.
    pub fn team_memory(&mut self, packet: &str) -> Result<String, ManagedFault> {
        let command: Command = decode(packet)?;
        let code = command.code();
        let reply = self.0.transact(command);
        let output = match reply {
            Ok(call @ Step::Call { .. }) => return Ok(encode(&call)?),
            Ok(Step::Ready(value)) if value.get("request").is_some() => value,
            Ok(Step::Ready(value)) => {
                let rendered = controls::rendered(value)?;
                json!({"result":{"value":rendered.value,"content":rendered.content,"admitted":true}})
            }
            Err(message) => {
                json!({"result":{"admitted":false,"error":{"name":"CodedError","code":code,"message":message}}})
            }
        };
        Ok(encode(&output)?)
    }
}
