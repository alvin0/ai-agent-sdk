//! The team owns the board, bounded peer credits and outstanding task notices.
use super::super::{
    JsonTeamSessions,
    controls::{LocalResult, failure, indented, invalid, read_arguments},
    mailbox::{Delivery, Input},
    timeline::Item,
    worker_setup::barriers::Caller,
};
use super::{
    Coordinator, Fault, ManagedFault, MemberId, Stamp, TeamRun, WireFault, caller_mail::Answer, decode, member_id,
};
use crate::{
    model::Message,
    run_engine::ToolOutcome,
    team::{Board, Notices, board_tools, managed_catalog::Tool},
};
mod mutations;
pub(in crate::run_engine::session::team_sessions) use mutations::Decision;
mod notices;
use serde::Deserialize;
use serde_json::{Value, json};
use std::{cell::RefCell, collections::BTreeMap};

pub(in crate::run_engine::session::team_sessions) struct Shared {
    pub(in crate::run_engine::session::team_sessions) board: Board,
    pub(in crate::run_engine::session::team_sessions) resident: bool,
    pending: Option<mutations::Pending>,
    pub(super) deadline: Option<u64>,
    notices: RefCell<Notices>,
    pub(super) limit: u64,
    pairs: BTreeMap<(String, String), u64>,
    pub(super) meetings: super::meeting::Meetings,
    /// Notices for the member whose tool runs now.
    own_notices: Vec<Message>,
}

fn unavailable() -> WireFault {
    WireFault::Run(Fault::InvalidConfig)
}

pub(super) fn instructions(team: &str, name: &str, guidance: &str) -> String {
    let text =
        crate::team::managed_collaboration::instructions(&json!({"team":team,"name":name,"instructions":guidance}));
    text.as_str().unwrap_or_default().to_owned()
}

impl Shared {
    pub(super) fn new(options: &Value) -> Result<Self, ManagedFault> {
        let mut board = Board::default();
        board
            .apply("configure", options)
            .map_err(|error| ManagedFault::Argument {
                code: "TEAM_TASK_LIMIT",
                message: error
                    .get("message")
                    .and_then(Value::as_str)
                    .unwrap_or("invalid board configuration")
                    .to_owned(),
            })?;
        let limit = match options.get("maxPeerTurnsPerPair") {
            None => 8,
            Some(value) => value
                .as_u64()
                .filter(|n| (1..=9_007_199_254_740_991).contains(n))
                .ok_or_else(|| ManagedFault::Argument {
                    code: "TEAM_PEER_TURN_LIMIT",
                    message: "collaboration.maxPeerTurnsPerPair must be a positive integer".into(),
                })?,
        };
        let mut timing = json!({"hook":options.get("leadHookTimeoutMs")});
        if let Some(ms) = options.get("joinTimeoutMs").or_else(|| options.get("workerTimeoutMs")) {
            timing
                .as_object_mut()
                .ok_or_else(unavailable)?
                .insert("requested".into(), ms.clone());
        }
        let deadline = crate::team::managed_collaboration::deadline(&timing)
            .map_err(|error| ManagedFault::Argument {
                code: "TEAM_JOIN_TIMEOUT",
                message: error.message,
            })?
            .as_u64();
        Ok(Self {
            deadline,
            board,
            resident: false,
            pending: None,
            notices: RefCell::default(),
            limit,
            pairs: BTreeMap::new(),
            meetings: super::meeting::Meetings::default(),
            own_notices: Vec::new(),
        })
    }

    fn charge(&mut self, from: &str, to: &str) -> (bool, u64, u64) {
        let pair = (from.min(to).to_owned(), from.max(to).to_owned());
        let used = self.pairs.entry(pair).or_default();
        let allow = *used < self.limit;
        *used += u64::from(allow);
        (allow, *used, self.limit)
    }
}

impl Coordinator {
    pub(in crate::run_engine::session::team_sessions) fn collaborating(&self) -> bool {
        self.collaboration.is_some()
    }

    fn offer_work(&self, op: &str, input: &Value) -> Vec<(MemberId, String)> {
        let Some(shared) = &self.collaboration else {
            return Vec::new();
        };
        if self.closing {
            return Vec::new();
        }
        let mut notices = Vec::new();
        let _ = Notices::run(&shared.notices, op, input, &mut |action, value| match action {
            "roster" => {
                let members = self
                    .members
                    .open_ids()
                    .filter_map(|id| {
                        let (name, _, _) = self.members.worker_identity(id)?;
                        let target = member_id(id).ok()?;
                        let told = notices.iter().any(|(member, _)| *member == target);
                        let idle = !told
                            && self.members.status(id) == Some(super::Status::Completed)
                            && !self.members.is_closing(id)
                            && !self.model_inputs.queued(target);
                        Some(json!({"name":name,"local":true,"status":if idle {"idle"} else {"busy"}}))
                    })
                    .collect::<Vec<_>>();
                Ok(json!({"lead":self.lead_name,"members":members}))
            }
            "inject" => {
                if let Some(member) = value
                    .get("name")
                    .and_then(Value::as_str)
                    .and_then(|name| self.address(name))
                    && let Some(text) = value.get("text").and_then(Value::as_str)
                {
                    notices.push((member, text.to_owned()));
                    return Ok(Value::Bool(true));
                }
                Ok(Value::Bool(false))
            }
            "wake" => Ok(Value::Null),
            _ => Err(Value::Null),
        });
        notices
    }
}

impl TeamRun {
    /// Take one credit of the pair. The answer is the refusal for a pair without credits.
    pub(in crate::run_engine::session::team_sessions) fn reserve_peer(
        &mut self,
        (sender, target): (MemberId, &str),
        stamp: &Stamp,
    ) -> Result<Option<ToolOutcome>, ManagedFault> {
        let owner = self.managed.as_mut().ok_or_else(unavailable)?;
        let from = owner.member_name(sender)?.to_owned();
        if owner.address(target).is_none() {
            let message = board_tools::unknown_member(target);
            return Ok(Some(failure("TOOL_FAILED", message)));
        }
        let (allow, used, limit) = owner
            .collaboration
            .as_mut()
            .ok_or_else(unavailable)?
            .charge(&from, target);
        owner.timeline.emit_member(sender, stamp, |_| {
            Some(Item::PeerBudget {
                member: from,
                used,
                limit,
                budget: "peer-turns",
                action: if allow { "consumed" } else { "exhausted" },
            })
        });
        if !allow {
            return Ok(Some(failure(
                "TEAM_PEER_TURN_LIMIT",
                "peer turn limit reached; publish findings on the task board".into(),
            )));
        }
        owner.note_work();
        Ok(None)
    }

    /// Send a message that costs a credit.
    pub(in crate::run_engine::session::team_sessions) fn peer_message(
        &mut self,
        (sender, call): (MemberId, Caller),
        (target, message, answer): (&str, &str, Answer),
        stamp: &Stamp,
    ) -> Result<LocalResult, ManagedFault> {
        if let Some(refusal) = self.reserve_peer((sender, target), stamp)? {
            return Ok(LocalResult::complete(refusal));
        }
        if let Some(owner) = self.managed.as_mut().filter(|owner| owner.sends_through_host()) {
            return owner.stage_tool_message((sender, call), (target, message, Delivery::Wakeup), answer);
        }
        if crate::provider_http::policy::js_trim(message).is_empty() {
            return Ok(LocalResult::complete(invalid("message must be a non-empty string")));
        }
        let sent = match self.model_local_message(
            (sender, target),
            (Input::Text(message.into()), Delivery::Wakeup, true),
            stamp,
        ) {
            Err(ManagedFault::Argument { message, .. } | ManagedFault::Roster { message, .. }) => Err(message),
            sent => Ok(sent?),
        };
        answer.outcome(sent).map(LocalResult::complete)
    }

    pub(in crate::run_engine::session::team_sessions) fn board_tool(
        &mut self,
        member: MemberId,
        (tool, raw): (Tool, &str),
        stamp: &Stamp,
    ) -> Result<ToolOutcome, ManagedFault> {
        let input = match arguments(tool, raw) {
            Ok(input) => input,
            Err(error) => {
                return Ok(ToolOutcome {
                    error: Some(error),
                    ..Default::default()
                });
            }
        };
        let result = if tool == Tool::TaskList {
            let owner = self.managed.as_mut().ok_or_else(unavailable)?;
            owner.collaboration.as_mut().ok_or_else(unavailable)?.board.apply(
                "list",
                &json!({"compact":board_tools::COMPACT_LIST,"ids":input.get("ids"),"status":input.get("status")}),
            )
        } else {
            self.change_task(member, (tool == Tool::TaskCreate, &input), stamp)?
                .map(Decision::wire)
        };
        match result {
            Ok(value) => indented(value),
            Err(error) => Ok(failure(
                error.get("code").and_then(Value::as_str).unwrap_or("TOOL_FAILED"),
                error.get("message").and_then(Value::as_str).unwrap_or_default().into(),
            )),
        }
    }
}

pub(in crate::run_engine::session::team_sessions) fn arguments(
    tool: Tool,
    raw: &str,
) -> Result<Value, crate::run_engine::protocol::ToolFailure> {
    let input = read_arguments(raw)?;
    let action = board_tools::operation(tool);
    if let Err(message) = validate(action, &input)
        && let Some(error) = invalid(&message).error
    {
        return Err(error);
    }
    Ok(input)
}
fn validate(action: &str, input: &Value) -> Result<(), String> {
    board_tools::parse(&json!(action), &mut |query, _| {
        Ok(match query {
            "keys" => input
                .as_object()
                .map_or(Value::Null, |obj| json!(obj.keys().collect::<Vec<_>>())),
            "validIds" => json!(input.get("ids").is_none_or(|ids| { board_tools::valid_ids(ids) })),
            // The JS policy host returns null for absence, but String(null) for explicit null.
            "status" if input.get("status").is_some_and(Value::is_null) => json!("null"),
            _ => input.get(query).cloned().unwrap_or_default(),
        })
    })
    .map(|_| ())
    .map_err(|error| error.message)
}

fn empty_filter() -> Value {
    json!({})
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
enum Command {
    Snapshot {},
    Settle {
        reply: Option<crate::run_engine::lifecycle_hooks::dispatch::Reply>,
    },
    List {
        #[serde(default = "empty_filter")]
        input: Value,
    },
    Parse {
        action: String,
        input: Value,
    },
    Change {
        actor: String,
        create: bool,
        input: Value,
        stamp: Stamp,
    },
}

impl JsonTeamSessions {
    pub fn board_command(&mut self, packet: &str) -> Result<String, ManagedFault> {
        let command: Command = decode(packet)?;
        let owner = self.0.managed.as_mut().ok_or_else(unavailable)?;
        let shared = owner.collaboration.as_mut().ok_or_else(unavailable)?;
        let result = match command {
            Command::Settle { reply } => self.0.settle_change(reply)?.map(Decision::wire),
            Command::Snapshot {} => shared.board.apply("snapshot", &Value::Null),
            Command::List { input } => shared.board.apply("list", &input),
            Command::Parse { action, input } => validate(&action, &input)
                .map(|()| Value::Null)
                .map_err(|message| json!({"name":"TypeError","message":message})),
            Command::Change {
                actor,
                create,
                input,
                stamp,
            } => {
                let Some(member) = owner.address(&actor) else {
                    return self.publish_wait_boundary(
                        &json!({"Err":{"name":"Error","message":board_tools::unknown_member(&actor)}}),
                        Vec::new(),
                    );
                };
                self.0
                    .request_change(member, (create, &input), &stamp)?
                    .map(Decision::wire)
            }
        };
        let result = result.map_err(board_error);
        self.publish_wait_boundary(&result, Vec::new())
    }
}

fn board_error(mut error: Value) -> Value {
    if let Some(fields) = error.as_object_mut() {
        let class = if fields.contains_key("code") {
            "AgentSdkError"
        } else {
            "Error"
        };
        fields.entry("name").or_insert(json!(class));
    }
    error
}
