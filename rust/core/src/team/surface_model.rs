use super::surface::field;
use super::surface::{array, flag, number, set, text, yes};
use crate::io::bridge::policy::{Effect, Fault};
use serde_json::{Map, Value, json};
use std::{cell::RefCell, collections::VecDeque};

pub(super) mod batch;
pub(crate) use batch::{check_batch_payload, owned_payload as owned_batch_payload};
mod batch_limits;
mod capabilities;
pub use capabilities::{ToolDepth, filter_tools_by_depth};
pub(crate) use capabilities::{missing_worker_guards, worker_access_name, worker_code_access};
mod coverage;
mod lazy;
pub(super) mod legacy;
pub(super) mod reports;
pub(super) mod result_page;
mod spawn_events;
mod tool_args;
pub(super) mod tools;

#[derive(Default)]
pub(super) struct Model {
    disclosure: lazy::Disclosure,
    coverage: coverage::Coverage,
    attachments: Map<String, Value>,
    ids: Map<String, Value>,
    jobs: Map<String, Value>,
    pending: u64,
    slots: u64,
    listeners: Vec<u64>,
    deliveries: VecDeque<Value>,
    delivering: bool,
}

type State = RefCell<Model>;
type Reply = Result<Value, Fault>;
const NIL: Value = Value::Null;
fn error(message: impl Into<String>) -> Fault {
    Fault::new("Error", message)
}
fn unknown(name: &str) -> Fault {
    error(format!("unknown worker '{name}'"))
}

impl Model {
    pub(super) fn call(state: &State, op: &str, input: &Value, host: &mut Effect<'_>) -> Reply {
        if op.starts_with("cap.") {
            return capabilities::call(op, input, host);
        }
        if op.starts_with("spawn.") {
            return spawn_events::call(op, input, host);
        }
        if op.starts_with("result.") {
            return result_page::call(op, input, host);
        }
        if op.starts_with("reports.") {
            return reports::call(op, input, host);
        }
        if op.starts_with("lazy.") {
            return lazy::call(state, op, input, host);
        }
        if op.starts_with("coverage.") {
            return state.borrow_mut().coverage.call(op, input);
        }
        if op.starts_with("batch.") {
            return batch::call(op, input, host);
        }
        if op.starts_with("legacy.") {
            return legacy::call(op, input, host);
        }
        if op.starts_with("args.") {
            return tool_args::parse(op, input, host);
        }
        if op.starts_with("tools.") {
            return tools::call(op, input, host);
        }
        if op.starts_with("input.") {
            return Self::input(state, op, input, host);
        }
        if op.starts_with("channel.") {
            return Self::channel(state, op, input, host);
        }
        Self::route(state, op, input, host)
    }

    fn route(state: &State, op: &str, input: &Value, host: &mut Effect<'_>) -> Reply {
        match op {
            "attach" | "instructions" => Self::attachment(state, op, input),
            "readResult" => {
                let name = text(input, "target");
                let expected = state.borrow().ids.get(name).cloned();
                let current = host("conversation", json!(name))?;
                if expected
                    .as_ref()
                    .is_none_or(|id| !current.is_null() && current.get("id") != Some(id))
                {
                    return Err(unknown(name));
                }
                Ok(NIL)
            }
            "sendRoute" => {
                let target = text(input, "target");
                let lead = state
                    .borrow()
                    .attachments
                    .get(target)
                    .is_some_and(|v| field(v, "role") == "lead");
                if yes(input, "full") && !lead {
                    return Ok(json!(send_worker_route(input)));
                }
                if !flag(host, "worker", json!(target))? && !lead {
                    return Err(unknown(target));
                }
                Ok(json!("context"))
            }
            "waitTargets" => wait_targets(input, host),
            _ => Err(error("Unknown team model operation")),
        }
    }

    fn input(state: &State, op: &str, input: &Value, host: &mut Effect<'_>) -> Reply {
        let target = text(input, "target");
        match op {
            "input.admit" => {
                let used = state.borrow().pending;
                let limit = number(input, "limit");
                if used as f64 >= limit {
                    host(
                        "budget",
                        json!({"kind":"budget","member":field(input, "from"),"budget":"pending-inputs",
                        "action":"exhausted","used":used,"limit":limit}),
                    )?;
                    return Err(error("Wait for a worker result before sending more tasks."));
                }
                let facts = host("admit", NIL)?;
                if facts.is_null() {
                    return Err(unknown(target));
                }
                let previous = state.borrow().jobs.get(target).cloned();
                let interrupt = yes(input, "interrupt");
                let held = interrupt && (yes(&facts, "owns") || field(&facts, "status") == "pending");
                if interrupt {
                    host("redirect", json!({"previous":previous,"held":held}))?;
                }
                let id = {
                    let mut state = state.borrow_mut();
                    state.pending += 1;
                    state.slots += 1;
                    state.slots
                };
                let plan = json!({"id":id,"previous":previous,"held":held,"interrupt":interrupt});
                host("start", plan.clone())?;
                state.borrow_mut().jobs.insert(target.into(), json!(id));
                Ok(NIL)
            }
            "input.get" => Ok(state.borrow().jobs.get(target).cloned().unwrap_or_default()),
            "input.outstanding" => Ok(json!(state.borrow().jobs)),
            "input.release" => {
                let mut state = state.borrow_mut();
                state.pending = state.pending.saturating_sub(1);
                if state.jobs.get(target) == input.get("id") {
                    state.jobs.shift_remove(target);
                }
                Ok(NIL)
            }
            _ => Err(error("Unknown team input operation")),
        }
    }

    fn channel(state: &State, op: &str, input: &Value, host: &mut Effect<'_>) -> Reply {
        match op {
            "channel.watch" => {
                let mut state = state.borrow_mut();
                state.slots += 1;
                let id = state.slots;
                state.listeners.push(id);
                Ok(json!(id))
            }
            "channel.unwatch" => {
                state.borrow_mut().listeners.retain(|id| input.as_u64() != Some(*id));
                Ok(NIL)
            }
            "channel.activity" => Ok(Self::notify(state, host)),
            "channel.deliver" => Self::deliver(state, input, host),
            _ => Err(error("Unknown team channel operation")),
        }
    }

    fn notify(state: &State, host: &mut Effect<'_>) -> Value {
        let mut last = 0;
        loop {
            let next = state.borrow().listeners.iter().copied().find(|id| *id > last);
            let Some(id) = next else { break };
            last = id;
            let _ = host("listener", json!(id));
        }
        NIL
    }

    fn deliver(state: &State, input: &Value, host: &mut Effect<'_>) -> Reply {
        {
            let mut state = state.borrow_mut();
            state.deliveries.push_back(input.clone());
            if state.delivering {
                return Ok(json!(true));
            }
            state.delivering = true;
        }
        let result = Self::drain(state, host);
        let mut state = state.borrow_mut();
        state.delivering = false;
        state.deliveries.clear();
        result
    }

    fn drain(state: &State, host: &mut Effect<'_>) -> Reply {
        let mut first = None;
        loop {
            let next = state.borrow_mut().deliveries.pop_front();
            let Some(next) = next else {
                return Ok(json!(first.unwrap_or(true)));
            };
            let count = host("observers", next)?.as_u64().unwrap_or_default();
            let mut delivered = true;
            for index in 0..count {
                delivered &= flag(host, "observer", json!(index)).unwrap_or(false);
            }
            first.get_or_insert(delivered);
        }
    }
}

fn wait_targets(input: &Value, host: &mut Effect<'_>) -> Reply {
    for name in array(input) {
        if !flag(host, "worker", name.clone())? {
            return Err(unknown(name.as_str().unwrap_or_default()));
        }
    }
    Ok(NIL)
}

fn send_worker_route(input: &Value) -> &'static str {
    if yes(input, "interrupt") && yes(input, "protected") {
        "protected"
    } else {
        "worker"
    }
}

impl Model {
    fn attachment(state: &State, op: &str, input: &Value) -> Reply {
        match op {
            "attach" => {
                let name = text(input, "name");
                let mut state = state.borrow_mut();
                state
                    .attachments
                    .retain(|name, _| array(field(input, "members")).contains(&json!(name)));
                state.attachments.insert(name.into(), field(input, "options").clone());
                if input
                    .get("options")
                    .unwrap_or(&Value::Null)
                    .get("role")
                    .unwrap_or(&Value::Null)
                    != "lead"
                {
                    state.ids.insert(name.into(), field(input, "conversationId").clone());
                }
                Ok(NIL)
            }
            "instructions" => {
                let name = input.as_str().unwrap_or_default();
                let state = state.borrow();
                let options = state.attachments.get(name).unwrap_or(&NIL);
                Ok(json!(super::prompt::attachment(
                    name,
                    field(options, "role") == "lead",
                    text(options, "instructions"),
                )))
            }
            _ => Err(error("Unknown attachment operation")),
        }
    }
}

pub(crate) use reports::{Dependency, dependency_page_text, dependency_summary};
