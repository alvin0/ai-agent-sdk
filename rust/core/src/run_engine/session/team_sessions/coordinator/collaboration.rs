//! The team owns the board, bounded peer credits and outstanding task notices.
use super::super::{
    JsonTeamSessions,
    controls::{failure, invalid, read_arguments, rendered},
    mailbox::{Delivery, Input},
    timeline::Item,
};
use super::{Coordinator, Fault, ManagedFault, MemberId, Stamp, TeamRun, WireFault, decode};
use crate::{
    run_engine::ToolOutcome,
    team::{Board, Notices, board_tools, managed_catalog::Tool},
};
mod mutations;
use serde::Deserialize;
use serde_json::{Value, json};
use std::{cell::RefCell, collections::BTreeMap};

pub(super) struct Shared {
    board: Board,
    pending: Option<mutations::Pending>,
    pub(super) deadline: Option<u64>,
    notices: RefCell<Notices>,
    limit: u64,
    pairs: BTreeMap<(String, String), u64>,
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
            pending: None,
            notices: RefCell::default(),
            limit,
            pairs: BTreeMap::new(),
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
                        let idle = self.members.available_for_input(id);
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
                    && member != MemberId::LEAD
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
    pub(in crate::run_engine::session::team_sessions) fn peer_message(
        &mut self,
        (sender, target): (MemberId, &str),
        message: &str,
        stamp: &Stamp,
    ) -> Result<ToolOutcome, ManagedFault> {
        let owner = self.managed.as_mut().ok_or_else(unavailable)?;
        let from = owner.member_name(sender)?.to_owned();
        if owner.address(target).is_none() {
            return Ok(failure("TOOL_FAILED", format!("unknown worker '{target}'")));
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
            return Ok(failure(
                "TEAM_PEER_TURN_LIMIT",
                "peer turn limit reached; publish findings on the task board".into(),
            ));
        }
        match self.model_local_message(
            (sender, target),
            (Input::Text(message.into()), Delivery::Wakeup, true),
            stamp,
        ) {
            Ok(value) => rendered(value),
            Err(ManagedFault::Argument { message, .. } | ManagedFault::Roster { message, .. }) => {
                Ok(failure("TOOL_FAILED", message))
            }
            Err(error) => Err(error),
        }
    }

    pub(in crate::run_engine::session::team_sessions) fn board_tool(
        &mut self,
        member: MemberId,
        (tool, raw): (Tool, &str),
        stamp: &Stamp,
    ) -> Result<ToolOutcome, ManagedFault> {
        let input = match read_arguments(raw) {
            Ok(value) => value,
            Err(error) => {
                return Ok(ToolOutcome {
                    error: Some(error),
                    ..ToolOutcome::default()
                });
            }
        };
        let action = match tool {
            Tool::TaskCreate => "create",
            Tool::TaskUpdate => "update",
            Tool::TaskList => "list",
            _ => return Err(unavailable().into()),
        };
        if let Err(error) = validate(action, &input) {
            return Ok(invalid(&error));
        }
        let result = if tool == Tool::TaskList {
            let owner = self.managed.as_mut().ok_or_else(unavailable)?;
            owner.collaboration.as_mut().ok_or_else(unavailable)?.board.apply(
                "list",
                &json!({"compact":true,"ids":input.get("ids"),"status":input.get("status")}),
            )
        } else {
            self.change_task(member, (tool == Tool::TaskCreate, &input), stamp)?
        };
        match result {
            Ok(value) => rendered(value),
            Err(error) => Ok(failure(
                error.get("code").and_then(Value::as_str).unwrap_or("TOOL_FAILED"),
                error.get("message").and_then(Value::as_str).unwrap_or_default().into(),
            )),
        }
    }

    fn publish_offers(&mut self, notices: Vec<(MemberId, String)>, stamp: &Stamp) -> Result<(), ManagedFault> {
        // All notices from one board commit share one wake for each recipient.
        let mut batches = BTreeMap::<MemberId, String>::new();
        for (member, text) in notices {
            let batch = batches.entry(member).or_default();
            if !batch.is_empty() {
                batch.push('\n');
            }
            batch.push_str(&text);
        }
        for (member, text) in batches {
            self.accept_model_input((MemberId::LEAD, member), (text, false), stamp)?;
        }
        Ok(())
    }

    pub(super) fn reoffer(&mut self, member: MemberId, stamp: &Stamp) -> Result<(), ManagedFault> {
        let owner = self.managed.as_mut().ok_or_else(unavailable)?;
        let name = owner.member_name(member)?.to_owned();
        let Some(shared) = owner.collaboration.as_mut() else {
            return Ok(());
        };
        let board = shared
            .board
            .apply("snapshot", &Value::Null)
            .map_err(|_| unavailable())?;
        let offers = owner.offer_work("closed", &json!({"name":name,"board":board}));
        self.publish_offers(offers, stamp)
    }
}

fn validate(action: &str, input: &Value) -> Result<(), String> {
    board_tools::parse(&json!(action), &mut |query, _| {
        Ok(match query {
            "keys" => input
                .as_object()
                .map_or(Value::Null, |obj| json!(obj.keys().collect::<Vec<_>>())),
            "validIds" => json!(input.get("ids").is_none_or(|ids| {
                ids.as_array()
                    .is_some_and(|ids| ids.len() <= 128 && ids.iter().all(Value::is_string))
            })),
            _ => input[query].clone(),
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
            Command::Settle { reply } => self.0.settle_change(reply)?,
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
                        &json!({"Err":{"name":"Error","message":format!("unknown team member '{actor}'")}}),
                        Vec::new(),
                    );
                };
                self.0.request_change(member, (create, &input), &stamp)?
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
