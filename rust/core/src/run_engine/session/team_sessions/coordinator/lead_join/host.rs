//! Keep the pending wake through interim and idle drains. Only a completed
//! synthesis consumes a wake and makes the next one eligible.
use super::{Advance, Coordinator, Fault, JsonSession, ManagedFault, Publication, Step, WireFault, encode, present};
use crate::run_engine::host_executor::{HostAction, HostOperation, WireAction};
type Terminal = WireAction<&'static str, [(); 0]>;
const EMPTY: [(); 0] = [];
use serde_json::{Value, json};

pub(super) struct Join<'a> {
    pub(super) managed: &'a mut Coordinator,
    pub(super) lead: &'a mut JsonSession,
}

enum Decision {
    Drain(Value),
    Synthesis(Step),
}
impl Join<'_> {
    fn decide(&mut self, advance: &Advance) -> Result<Decision, ManagedFault> {
        let active = self
            .managed
            .lead_join
            .active
            .as_mut()
            .filter(|a| Some(a.id) == advance.invocation && a.cancelling.is_empty())
            .ok_or(WireFault::Run(Fault::CompletionOrder))?;
        if active.manual {
            return Ok(Decision::Drain(json!({"action":Terminal::Finish{value:()}})));
        }
        let k = if std::mem::take(&mut active.interim) {
            "take"
        } else if advance.running {
            "idle"
        } else {
            return self.managed.next_lead_join(self.lead, advance).map(Decision::Synthesis);
        };
        // The team has recorded why such a run failed. The step after it decides what that means.
        let rejected = if k == "take" {
            Terminal::call("advance", EMPTY)
        } else {
            Terminal::Throw { key: "original" }
        };
        Ok(Decision::Drain(
            json!({"action":WireAction::call(k,EMPTY),"save":k=="take","caller":k=="take","rejected":rejected,
                "ticket":advance.wake}),
        ))
    }

    pub(super) fn publish(&mut self, advance: Advance) -> Result<String, ManagedFault> {
        match self.resume(advance) {
            HostAction::Throw(e) => Err(e),
            HostAction::Finish(packet) | HostAction::Effect(packet) => Ok(packet),
        }
    }

    fn issue(&mut self, advance: &Advance) -> Result<HostAction<String, String, ManagedFault>, ManagedFault> {
        self.managed.open_round()?;
        let step = match self.decide(advance)? {
            Decision::Drain(step) => {
                // This step changes no other state, so the host delivers nothing.
                let packet = encode(&json!({"step":step,"order":EMPTY}))?;
                return Ok(
                    if step.pointer("/action/op").and_then(Value::as_str) == Some("finish") {
                        HostAction::Finish(packet)
                    } else {
                        HostAction::Effect(packet)
                    },
                );
            }
            Decision::Synthesis(step) => step,
        };
        let managed = &mut self.managed;
        let timeline = managed.take_timeline()?;
        let mail = managed.take_mail();
        let event = if let Step::Exhausted { used, limit } = step {
            Some(managed.timeline.synthesis_exhausted(
                (&managed.identity.team_id, &managed.lead_name),
                (used, limit),
                &advance.stamp,
            ))
        } else {
            None
        };
        let step = match step {
            Step::WaitForMembers { members } => wait_step(managed, members),
            Step::WaitForLead => {
                json!({"action":WireAction::call("idle",EMPTY),"save":false,"rejected":Terminal::Throw{key:"original"}})
            }
            Step::Wake { id, .. } => {
                json!({"action":WireAction::call("wake",EMPTY),
                    "ticket":id,"save":true,"caller":true,"rejected":Terminal::call("advance", EMPTY)})
            }
            Step::Failed { message } => json!({"action":Terminal::Throw{key:"error"},
                "message":crate::team::coordination::synthesis_failure(&message)}),
            Step::Closed => json!({"action":Terminal::Throw{key:"closed"}}),
            Step::Finished | Step::Exhausted { .. } => json!({"action":Terminal::Finish{value:()}}),
        };
        let terminal = step.pointer("/action/op").and_then(Value::as_str) != Some("callUser");
        let order = present([
            ("timeline", timeline.is_some()),
            ("event", event.is_some()),
            ("mail", !mail.is_empty()),
        ]);
        let packet = encode(&Publication {
            order,
            step,
            timeline,
            event,
            mail,
        })?;
        Ok(if terminal {
            HostAction::Finish(packet)
        } else {
            HostAction::Effect(packet)
        })
    }
}

/// The step of a host that waits for the team while a run takes the join over.
pub(super) fn follow() -> Result<String, ManagedFault> {
    Ok(encode(
        &json!({"step":{"action":Terminal::Finish{value:()},"follow":true},"order":EMPTY}),
    )?)
}

fn wait_step(managed: &Coordinator, members: Vec<super::MemberId>) -> Value {
    let timeout = join_deadline(managed);
    let mut call = json!({"action":WireAction::call("wait",(members,)),"signal":true,"save":false,
        "rejected":Terminal::Throw{key:"original"}});
    if let (Some(ms), Some(fields)) = (timeout, call.as_object_mut()) {
        fields.insert("timeoutMs".into(), json!(ms));
        fields.insert("caller".into(), json!(true));
        fields.insert("deadline".into(), json!(Terminal::call("expire", EMPTY)));
    }
    call
}

impl HostOperation for Join<'_> {
    type Receipt = Advance;
    type Output = String;
    type Effect = String;
    type Error = ManagedFault;
    fn resume(&mut self, advance: Advance) -> HostAction<String, String, ManagedFault> {
        self.issue(&advance).unwrap_or_else(HostAction::Throw)
    }
}

fn join_deadline(managed: &Coordinator) -> Option<u64> {
    let active = managed.lead_join.active.as_ref()?;
    if active.returned && !active.timed_out {
        managed.collaboration.as_ref()?.deadline
    } else {
        None
    }
}
