use super::surface::field;
use super::surface::set;
use super::surface::{array, flag, number, text, yes};
use crate::io::bridge::policy::{Effect, Fault};
use serde_json::{Value, json};
use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
};

#[derive(Default)]
struct Member {
    view: Value,
    provisional: bool,
    run: Option<Value>,
    usage: Option<Value>,
    settlement: Option<(Option<Value>, bool)>,
}

#[derive(Default)]
pub(super) struct Observation {
    envelope: Value,
    live_ancestry: bool,
    origin: f64,
    sequence: u64,
    members: Vec<Member>,
    positions: HashMap<String, usize>,
    active: HashSet<String>,
    information: u64,
    last_information: Option<u64>,
    activations: HashMap<String, Value>,
    pending: Option<(String, String)>,
}

type State = RefCell<Observation>;
type Reply = Result<Value, Fault>;
const NIL: Value = Value::Null;

impl Observation {
    pub(super) fn call(state: &State, op: &str, input: &Value, host: &mut Effect<'_>) -> Reply {
        let name = text(input, "member");
        match op {
            "init" => {
                let mut envelope = json!({"teamId":field(input, "teamId"),
                    "depth":number(input,"depth"),
                    "schemaVersion":1});
                copy(input, &mut envelope, "parentTeamId");
                *state.borrow_mut() = Self {
                    envelope,
                    live_ancestry: yes(input, "liveAncestry"),
                    origin: number(input, "origin"),
                    ..Self::default()
                };
            }
            "child" => {
                let live = state.borrow().live_ancestry;
                let depth = if live {
                    host("childDepth", NIL)?.as_f64().unwrap_or_default()
                } else {
                    number(&state.borrow().envelope, "depth")
                };
                return Ok(json!({"parentTeamId":field(&state.borrow().envelope, "teamId"), "depth": depth + 1.0}));
            }
            "record" => return Self::publish(state, input.clone(), true, host),
            "attach" => Self::attach(state, input, false, host)?,
            "input" => state.borrow_mut().input(name),
            "accepted" => {
                let mut state = state.borrow_mut();
                let source = if state.member(name).is_none_or(|m| number(&m.view, "runs") == 0.0) {
                    "initial"
                } else {
                    "follow-up"
                };
                state.activate(name, json!({"source":source,"sender":field(input, "sender")}));
            }
            "wake" => return Self::wake(state, input, host),
            "outcome" => return Self::outcome(state, input, host),
            "snapshot" => return Self::snapshot(state, input, host),
            "observe" => return Self::observe(state, name, field(input, "event"), host),
            "clear" => state.borrow_mut().clear(),
            "budget"
                if input
                    .get("reason")
                    .unwrap_or(&Value::Null)
                    .get("kind")
                    .unwrap_or(&Value::Null)
                    == "budget-exhausted" =>
            {
                return Self::record(
                    state,
                    json!({"kind":"budget","member":name,
                    "budget":field(field(input, "reason"), "budget"),"action":"exhausted"}),
                    host,
                );
            }
            "budget" => {}
            _ => return Err(Fault::new("Error", "Unknown team observation operation")),
        }
        Ok(NIL)
    }

    fn member(&mut self, name: &str) -> Option<&mut Member> {
        self.members.get_mut(*self.positions.get(name)?)
    }

    fn input(&mut self, name: &str) {
        if self.member(name).is_some_and(|m| field(&m.view, "role") == "lead") {
            self.information += 1;
        }
    }

    fn activate(&mut self, name: &str, activation: Value) {
        if self
            .activations
            .get(name)
            .is_none_or(|a| field(a, "source") != "settlement")
        {
            self.activations.insert(name.into(), activation);
        }
    }

    fn envelope(state: &State, host: &mut Effect<'_>) -> Reply {
        let (mut envelope, origin, sequence, live) = {
            let s = state.borrow();
            (s.envelope.clone(), s.origin, s.sequence, s.live_ancestry)
        };
        // A caller can mutate the ancestry or reenter the team in a getter.
        // Release the state borrow before requesting the host projection.
        if live {
            let ancestry = host("ancestry", NIL)?;
            set(&mut envelope, "depth", json!(number(&ancestry, "depth")));
            copy(&ancestry, &mut envelope, "parentTeamId");
        }
        set(&mut envelope, "sequence", json!(sequence));
        set(&mut envelope, "occurredAt", host("date", NIL)?);
        set(
            &mut envelope,
            "elapsedMs",
            json!((host("now", NIL)?.as_f64().unwrap_or_default() - origin).max(0.0)),
        );
        Ok(envelope)
    }

    fn record(state: &State, event: Value, host: &mut Effect<'_>) -> Reply {
        Self::publish(state, event, false, host)
    }

    fn publish(state: &State, mut event: Value, from_host: bool, host: &mut Effect<'_>) -> Reply {
        let kind = text(&event, "kind");
        if kind == "spawn-failed" {
            let date = host("date", NIL)?;
            if let Some(member) = state.borrow_mut().member(text(&event, "member")) {
                set(&mut member.view, "status", json!("failed"));
                set(&mut member.view, "settledAt", date);
            }
        }
        let sequence = {
            let mut state = state.borrow_mut();
            if matches!(kind, "notice-delivered" | "board-operation") {
                state.information += 1;
            }
            state.sequence += 1;
            state.sequence
        };
        if flag(host, "listening", NIL)? {
            if from_host {
                event = host("record", event)?;
            }
            extend(&mut event, Self::envelope(state, host)?);
            set(&mut event, "sequence", json!(sequence));
            set(&mut event, "type", json!("team-timeline"));
            host("emit", event)?;
        }
        Ok(NIL)
    }

    fn attach(state: &State, input: &Value, provisional: bool, host: &mut Effect<'_>) -> Result<(), Fault> {
        let name = text(input, "name");
        {
            let mut state = state.borrow_mut();
            if let Some(member) = state.member(name)
                && (member.provisional || field(&member.view, "conversationId") == field(input, "conversationId"))
            {
                copy(input, &mut member.view, "agentId");
                copy(input, &mut member.view, "role");
                copy(input, &mut member.view, "conversationId");
                set(&mut member.view, "attached", json!(true));
                member.provisional = false;
                return Ok(());
            }
        }
        let mut view = json!({"name":name,"agentId":field(input, "agentId"),"role":field(input, "role"),"attached":true,
            "status":field(input, "status"),
                "attachedAt":host("date",NIL)?,
                "durationMs":0,
                "modelCalls":0,
                "runs":0,
                "activeRuns":0});
        copy(input, &mut view, "conversationId");
        let mut state = state.borrow_mut();
        let entry = Member {
            view,
            provisional,
            ..Member::default()
        };
        if let Some(old) = state.member(name) {
            let old = std::mem::replace(old, entry);
            if let Some(run) = old.run.and_then(|id| id.as_str().map(str::to_owned)) {
                state.active.remove(&run);
            }
        } else {
            let index = state.members.len();
            state.positions.insert(name.into(), index);
            state.members.push(entry);
        }
        Ok(())
    }

    fn wake(state: &State, input: &Value, host: &mut Effect<'_>) -> Reply {
        let name = text(input, "member");
        let reason = text(input, "reason");
        {
            let mut state = state.borrow_mut();
            let mut activation = json!({"source":reason});
            copy(input, &mut activation, "sender");
            state.activate(name, activation);
            if state.member(name).is_none_or(|m| field(&m.view, "role") != "lead") {
                return Ok(NIL);
            }
            if state.pending.as_ref().is_none_or(|(_, reason)| reason != "settlement") {
                state.pending = Some((name.into(), reason.into()));
            }
        }
        Self::record(state, json!({"kind":"lead-woken","member":name,"reason":reason}), host)
    }

    fn outcome(state: &State, input: &Value, host: &mut Effect<'_>) -> Reply {
        let name = text(input, "member");
        if state.borrow_mut().member(name).is_none() {
            return Ok(NIL);
        }
        let settled = host("date", NIL)?;
        let outcome = field(input, "outcome");
        let status = field(outcome, "status")
            .as_str()
            .unwrap_or(if field(outcome, "kind") == "completed" {
                "completed"
            } else {
                "failed"
            });
        let mut event = json!({"kind":"worker-settled","member":name,"status":status});
        {
            let mut state = state.borrow_mut();
            let Some(member) = state.member(name) else {
                return Ok(NIL);
            };
            set(&mut member.view, "status", json!(status));
            set(&mut member.view, "settledAt", settled);
            if field(&member.view, "role") != "peer" {
                return Ok(NIL);
            }
            let report = input.get("report");
            let run = input
                .get("report")
                .unwrap_or(&Value::Null)
                .get("runId")
                .cloned()
                .or_else(|| member.run.clone());
            if member
                .settlement
                .as_ref()
                .is_some_and(|(prior, explicit)| prior == &run && (*explicit || report.is_none()))
            {
                return Ok(NIL);
            }
            member.settlement = Some((run.clone(), report.is_some()));
            if let Some(run) = run {
                set(&mut event, "runId", run);
            }
            let usage = field(input, "report").get("usage").or(member
                .usage
                .as_ref()
                .filter(|_| number(&member.view, "activeRuns") == 0.0));
            if let Some(usage) = usage {
                set(&mut event, "usage", usage.clone());
            }
        }
        Self::record(state, event, host)
    }

    fn snapshot(state: &State, current: &Value, host: &mut Effect<'_>) -> Reply {
        let mut view = Self::envelope(state, host)?;
        let current: HashMap<_, _> = array(current)
            .iter()
            .map(|m| (text(m, "name"), text(m, "status")))
            .collect();
        let members = state
            .borrow()
            .members
            .iter()
            .map(|m| {
                let mut view = m.view.clone();
                let status = current.get(text(&view, "name")).copied();
                set(&mut view, "attached", json!(status.is_some()));
                if let Some(status @ ("pending" | "running")) = status {
                    set(&mut view, "status", json!(status));
                }
                view
            })
            .collect::<Vec<_>>();
        set(&mut view, "members", json!(members));
        Ok(view)
    }
}

fn copy(input: &Value, out: &mut Value, key: &str) {
    if let Some(value) = input.get(key) {
        set(out, key, value.clone());
    }
}

fn extend(out: &mut Value, input: Value) {
    if let (Some(out), Value::Object(input)) = (out.as_object_mut(), input) {
        out.extend(input);
    }
}

mod run;

impl Observation {
    fn clear(&mut self) {
        self.members.clear();
        self.positions.clear();
        self.active.clear();
        self.pending = None;
        self.activations.clear();
    }
}
