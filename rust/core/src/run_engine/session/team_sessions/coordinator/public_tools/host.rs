//! A ticket names one reservation in TeamRun. Release it before publishing
//! a thrown callback handle, even if cancellation raced with the rejection.
use super::super::closing::CancellationId;
use super::{EffectId, JsonTeamSessions, ManagedFault, MemberId, ResultStep, Stamp, Start, WaitWake};
use crate::run_engine::{
    host_executor::{HostAction, HostOperation, WireAction, WireReply},
    wire::{WireFault, decode},
};
use crate::team::host_ports::{control_exit, control_receipt, failure_class};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum Ticket {
    Wait(EffectId),
    Prepare(EffectId),
    Cancel(CancellationId),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Callback {
    pub(super) ticket: Ticket,
    pub(super) stamp: Stamp,
    reply: WireReply<String, Outcome>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Outcome {
    failed: bool,
    aborted: bool,
    value: Option<Value>,
}

impl Callback {
    fn rethrow(&self) -> bool {
        self.reply.value.failed && (!self.reply.value.aborted || matches!(self.ticket, Ticket::Cancel(_)))
    }
    pub(super) fn wake(&self) -> WaitWake {
        let value = self.reply.value.value.as_ref().and_then(Value::as_str);
        match control_receipt([
            matches!(self.ticket, Ticket::Cancel(_)),
            matches!(self.ticket, Ticket::Prepare(_)),
            self.reply.value.failed,
            self.reply.value.aborted,
            value == Some("interrupted"),
            value == Some("timedOut"),
        ]) {
            "failed" => WaitWake::Failed,
            "cancelled" => WaitWake::Cancelled,
            "timedOut" => WaitWake::TimedOut,
            "interrupted" => WaitWake::Interrupted,
            _ => WaitWake::Progress,
        }
    }
}
type Terminal = WireAction<&'static str, [(); 0], Option<Value>>;
enum Receipt<'a> {
    Open(Start<'a>),
    Callback(Callback),
}
struct Control<'a> {
    owner: &'a mut JsonTeamSessions,
    member: MemberId,
}
type Action = HostAction<Value, Value, ManagedFault>;
impl<'b> HostOperation for Control<'b> {
    type Receipt = Receipt<'b>;
    type Effect = Value;
    type Output = Value;
    type Error = ManagedFault;
    fn resume(&mut self, receipt: Self::Receipt) -> Action {
        let result = match receipt {
            Receipt::Open(start) => self.owner.begin(self.member, start),
            Receipt::Callback(callback) => self.owner.settle(self.member, callback),
        };
        match result {
            Err(fault) => HostAction::Throw(fault),
            Ok(ResultStep::Complete { result, preserve }) => {
                let check_abort = control_exit([true, preserve, true]) == "abort";
                if let Some(error) = result.error {
                    let name = failure_class(&error.code);
                    HostAction::Finish(json!({"action":Terminal::Throw{key:"error"},
                "error":{"name":name,
                          "code":error.code,
                "message":error.message},"checkAbort":check_abort}))
                } else {
                    HostAction::Finish(json!({"action":Terminal::Finish{value:result.value},"checkAbort":check_abort}))
                }
            }
            Ok(ResultStep::Cancel { command }) => {
                HostAction::Effect(json!({"action":WireAction::call("cancel",(command.target, (), true)),
                "ticket":Ticket::Cancel(command.cancellation),
                    "checkAbort":true,"signal":false}))
            }
            Ok(ResultStep::Preparing { effect, targets }) => {
                HostAction::Effect(json!({"action":WireAction::call("prepare",(targets,)),
                "ticket":Ticket::Prepare(effect),
                    "checkAbort":true,"signal":true}))
            }
            Ok(ResultStep::Waiting {
                effect,
                targets,
                remaining_ms,
            }) => HostAction::Effect(json!({"action":WireAction::call("wait",(targets,remaining_ms)),
                "ticket":Ticket::Wait(effect),
                    "checkAbort":true,"signal":true})),
        }
    }
}
impl JsonTeamSessions {
    pub fn start_control(&mut self, member: f64, input: &str) -> Result<String, ManagedFault> {
        let member = MemberId::from_js(member)?;
        let start = serde_json::from_str(input).map_err(WireFault::Input)?;
        self.publish_control(member, Receipt::Open(start))
    }
    pub(in crate::run_engine::session::team_sessions) fn start_checked(
        &mut self,
        member: MemberId,
        (tool, checked): (super::Tool, Box<super::controls::Checked>),
        input: &str,
    ) -> Result<String, ManagedFault> {
        let mut start: Start<'_> = serde_json::from_str(input).map_err(WireFault::Input)?;
        if start.tool != tool || start.public.is_some() {
            return Err(WireFault::Run(crate::run_engine::Fault::CompletionKind).into());
        }
        start.checked = Some(checked);
        self.publish_control(member, Receipt::Open(start))
    }

    pub fn resume_control(&mut self, member: f64, input: &str) -> Result<String, ManagedFault> {
        let member = MemberId::from_js(member)?;
        let callback: Callback = decode(input)?;
        let expected = match callback.ticket {
            Ticket::Cancel(_) => "cancel",
            Ticket::Prepare(_) => "prepare",
            Ticket::Wait(_) => "wait",
        };
        if callback.reply.key != expected {
            return Err(WireFault::Run(crate::run_engine::Fault::CompletionKind).into());
        }
        self.publish_control(member, Receipt::Callback(callback))
    }
    fn publish_control(&mut self, member: MemberId, receipt: Receipt<'_>) -> Result<String, ManagedFault> {
        let stopped = matches!(&receipt,Receipt::Open(start) if start.aborted);
        let rethrow = matches!(&receipt,Receipt::Callback(c) if c.rethrow());
        let mut packet = match (Control { owner: self, member }).resume(receipt) {
            HostAction::Throw(error) => return Err(error),
            HostAction::Effect(value) | HostAction::Finish(value) => value,
        };
        if rethrow {
            packet = json!({"action":Terminal::Throw{key:"original"},"checkAbort":false,
                "error":packet.get("error")});
        }
        let ready = if stopped {
            Vec::new()
        } else {
            std::mem::take(&mut self.0.newly_ready)
        };
        self.publish_wait_boundary(&packet, ready)
    }
}
