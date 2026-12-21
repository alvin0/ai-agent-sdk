use super::surface::set;
use super::surface::{array, flag, number, text, yes};
use crate::{
    interop::{team_progress_delay, team_progress_report_action, team_progress_stop_blocks},
    io::bridge::policy::{Effect, Fault},
};
use serde_json::{Value, json};
use std::{cell::RefCell, collections::HashMap};

mod report;
use report::Activity;

#[derive(Clone, Default)]
struct Budget {
    started: f64,
    at: String,
    reports: u64,
}
#[derive(Clone)]
struct Schedule {
    id: u64,
    owner: u64,
    interval: f64,
    targets: Option<Vec<Value>>,
    budget: Budget,
    admitted: f64,
    failures: f64,
    next: Option<Value>,
}

#[derive(Default)]
pub(super) struct Progress {
    limits: HashMap<String, f64>,
    enabled: bool,
    lead: String,
    current: Option<Schedule>,
    previous: Option<Value>,
    serial: u64,
    invocation: u64,
    managed: bool,
    owner: Option<u64>,
    budget: Option<Budget>,
    blocked: Option<String>,
    last_activity: f64,
    ticking: bool,
    stopping: bool,
    activity: HashMap<String, Activity>,
}

type State = RefCell<Progress>;
type Reply = Result<Value, Fault>;
const NIL: Value = Value::Null;
fn clock(host: &mut Effect<'_>) -> Result<f64, Fault> {
    Ok(host("now", NIL)?.as_f64().unwrap_or_default())
}
fn error(message: impl Into<String>) -> Fault {
    Fault::new("Error", message)
}

impl Progress {
    pub(super) fn call(state: &State, op: &str, input: &Value, host: &mut Effect<'_>) -> Reply {
        match op {
            "init" => Self::init(state, input, host),
            "begin" => Self::begin(state, input, host),
            "finish" => Self::finish(state, input, host),
            "configure" => Self::configure(state, input, host),
            "activity" => Self::activity(state, input, host),
            "timeline" => Self::timeline(state, input, host),
            "state" => {
                let current = state.borrow().current.clone();
                match current {
                    Some(s) => Ok(Self::view(&s, Self::targets(&s, host)?, None)),
                    None => Ok(state
                        .borrow()
                        .previous
                        .clone()
                        .unwrap_or(json!({"active":false,"reportsSent":0}))),
                }
            }
            "abort" => {
                if Self::current(state, input.as_u64().unwrap_or_default()) {
                    Self::stop(state, "aborted", host)?;
                }
                Ok(NIL)
            }
            "stop" => Self::stop(state, input.as_str().unwrap_or("host"), host),
            "settle" => Self::settle(state, false, host).map(Value::Bool),
            "tick" => Self::tick(state, input.as_u64().unwrap_or_default(), host),
            "dispose" => {
                Self::stop(state, "closed", host)?;
                host("dispose", NIL)?;
                let mut state = state.borrow_mut();
                state.activity.clear();
                state.owner = None;
                state.blocked = None;
                Ok(NIL)
            }
            _ => Err(error("Unknown team progress operation")),
        }
    }

    fn init(state: &State, input: &Value, host: &mut Effect<'_>) -> Reply {
        let defaults = [
            ("minIntervalMs", 5000),
            ("maxIntervalMs", 600_000),
            ("maxDurationMs", 1_800_000),
            ("maxReports", 120),
            ("stalledIntervals", 3),
            ("stallFloorMs", 300_000),
            ("maxConsecutiveFailures", 2),
        ];
        let mut values = serde_json::Map::new();
        for (key, value) in defaults {
            values.insert(key.into(), json!(value));
        }
        if let Some(options) = input.get("options").and_then(Value::as_object) {
            values.extend(options.clone());
        }
        let mut limits = HashMap::new();
        for (key, value) in values {
            let value = value
                .as_u64()
                .filter(|n| (1..=2_147_483_647).contains(n))
                .ok_or_else(|| Fault::new("TypeError", format!("{key} must be a positive timer-safe integer")))?;
            limits.insert(key, value as f64);
        }
        if limits.get("minIntervalMs") > limits.get("maxIntervalMs") {
            return Err(Fault::new("TypeError", "minIntervalMs exceeds maxIntervalMs"));
        }
        let enabled = yes(input, "enabled");
        *state.borrow_mut() = Self {
            limits,
            enabled,
            lead: text(input, "lead").into(),
            ..Self::default()
        };
        host("subscribe", NIL)?;
        Ok(json!(enabled))
    }

    fn limit(state: &State, key: &str) -> f64 {
        state.borrow().limits.get(key).copied().unwrap_or_default()
    }

    fn begin(state: &State, input: &Value, host: &mut Effect<'_>) -> Reply {
        let managed = yes(input, "managed");
        if !managed && state.borrow().managed {
            return Ok(NIL);
        }
        Self::stop(state, "run-ended", host)?;
        let id = {
            let mut state = state.borrow_mut();
            state.invocation += 1;
            let id = state.invocation;
            state.owner = Some(id);
            state.managed = managed;
            state.budget = None;
            state.blocked = None;
            id
        };
        host("owner", json!({"id": id, "managed":managed}))?;
        Ok(json!(id))
    }

    fn finish(state: &State, input: &Value, host: &mut Effect<'_>) -> Reply {
        let owner = input.get("owner").map_or_else(|| state.borrow().owner, Value::as_u64);
        let Some(owner) = owner else { return Ok(NIL) };
        if state.borrow().owner != Some(owner) {
            return Ok(NIL);
        }
        let reason = text(input, "reason");
        let owned = state.borrow().current.as_ref().is_some_and(|s| s.owner == owner);
        let result = (|| {
            if owned && (reason == "aborted" || !Self::settle(state, true, host)?) {
                Self::stop(state, reason, host)?;
            }
            Ok(NIL)
        })();
        let mut state = state.borrow_mut();
        if state.owner == Some(owner) {
            state.owner = None;
            state.managed = false;
            state.budget = None;
        }
        result
    }

    fn blocked(state: &State) -> Result<(), Fault> {
        match state.borrow().blocked.as_deref() {
            Some("host") => Err(error("progress updates were stopped by the host for this run")),
            Some(reason) => Err(error(format!("progress updates were stopped ({reason}) for this run"))),
            None => Ok(()),
        }
    }

    fn configure(state: &State, input: &Value, host: &mut Effect<'_>) -> Reply {
        let delivering = {
            let s = state.borrow();
            s.stopping || s.ticking
        };
        if delivering {
            return Err(error("progress schedule is delivering; retry after delivery"));
        }
        if yes(input, "stop") {
            Self::stop(state, "requested", host)?;
            return Ok(json!({"scheduled":false}));
        }
        Self::blocked(state)?;
        let interval = number(input, "interval_ms")
            .clamp(Self::limit(state, "minIntervalMs"), Self::limit(state, "maxIntervalMs"));
        let old = state.borrow().current.clone();
        if let Some(s) = old
            && s.targets.is_none()
            && input.get("targets").is_none()
            && s.interval == interval
            && Self::lead_alive(state, host)?
            && !flag(host, "aborted", json!(s.owner))?
            && state.borrow().owner == Some(s.owner)
        {
            return Ok(json!({"scheduled":true,"interval_ms":interval,"targets":Self::targets(&s, host)?}));
        }
        Self::replace(state, input, host, interval)
    }

    fn replace(state: &State, input: &Value, host: &mut Effect<'_>, interval: f64) -> Reply {
        Self::stop(state, "replaced", host)?;
        Self::blocked(state)?;
        if !state.borrow().enabled {
            return Err(error("progress updates disabled"));
        }
        host("checkClosed", NIL)?;
        let owner = state.borrow().owner;
        let Some(owner) = owner else {
            return Err(error("progress updates require a live lead invocation"));
        };
        if !Self::lead_alive(state, host)? {
            return Err(error("progress updates require a live lead invocation"));
        }
        host("checkOwner", json!(owner))?;
        let targets = input
            .get("targets")
            .map(|requested| Self::validate_targets(requested, host))
            .transpose()?;
        let budget = state.borrow().budget.clone();
        let budget = match budget {
            Some(budget) => budget,
            None => Budget {
                started: clock(host)?,
                at: host("date", NIL)?.as_str().unwrap_or_default().into(),
                reports: 0,
            },
        };
        let admitted = clock(host)?;
        let s = {
            let mut state = state.borrow_mut();
            state.serial += 1;
            let s = Schedule {
                id: state.serial,
                owner,
                interval,
                targets,
                budget: budget.clone(),
                admitted,
                failures: 0.0,
                next: None,
            };
            state.budget = Some(budget);
            for activity in state.activity.values_mut() {
                activity.reported = activity.calls;
            }
            state.current = Some(s.clone());
            s
        };
        host("bind", json!({"id":s.id,"owner":owner}))?;
        if !Self::settle(state, false, host)? {
            Self::arm(state, &s, host)?;
        }
        Ok(json!({"scheduled":Self::current(state,s.id),"interval_ms":interval,"targets":Self::targets(&s,host)?}))
    }

    fn validate_targets(input: &Value, host: &mut Effect<'_>) -> Result<Vec<Value>, Fault> {
        let workers = host("workers", NIL)?;
        let mut targets = Vec::new();
        for name in array(input) {
            if !targets.contains(name) {
                targets.push(name.clone());
            }
        }
        if targets.is_empty() || targets.iter().any(|name| !array(&workers).contains(name)) {
            return Err(Fault::new("TypeError", "targets must name current managed workers"));
        }
        Ok(targets)
    }

    fn current(state: &State, id: u64) -> bool {
        state.borrow().current.as_ref().is_some_and(|s| s.id == id)
    }

    fn lead_alive(state: &State, host: &mut Effect<'_>) -> Result<bool, Fault> {
        let managed = state.borrow().managed;
        Ok(managed || flag(host, "running", NIL)?)
    }

    fn targets(s: &Schedule, host: &mut Effect<'_>) -> Reply {
        s.targets
            .as_ref()
            .map_or_else(|| host("workers", NIL), |names| Ok(json!(names)))
    }

    fn view(s: &Schedule, targets: Value, reason: Option<&str>) -> Value {
        let mut view = json!({"active":reason.is_none(),"intervalMs":s.interval,
            "targets":targets,"startedAt":s.budget.at,"reportsSent":s.budget.reports});
        if let Some(reason) = reason {
            set(&mut view, "reason", json!(reason));
        } else if let Some(next) = &s.next {
            set(&mut view, "nextAt", next.clone());
        }
        view
    }

    fn stop(state: &State, reason: &str, host: &mut Effect<'_>) -> Reply {
        let s = {
            let mut state = state.borrow_mut();
            if state.blocked.is_none() && state.owner.is_some() && team_progress_stop_blocks(reason) {
                state.blocked = Some(reason.into());
            }
            state.current.take()
        };
        let Some(s) = s else { return Ok(NIL) };
        host("disarm", NIL)?;
        state.borrow_mut().previous = Some(Self::view(&s, Self::targets(&s, host)?, Some(reason)));
        state.borrow_mut().stopping = true;
        let _ = Self::deliver(state, &s, Some(reason), host);
        state.borrow_mut().stopping = false;
        Ok(NIL)
    }

    fn settle(state: &State, ended: bool, host: &mut Effect<'_>) -> Result<bool, Fault> {
        let current = state.borrow().current.clone();
        let Some(s) = current else { return Ok(true) };
        let targets = Self::targets(&s, host)?;
        if flag(host, "busy", targets)? || (s.targets.is_none() && !ended && Self::lead_alive(state, host)?) {
            return Ok(false);
        }
        Self::stop(state, "settled", host)?;
        Ok(true)
    }

    fn arm(state: &State, s: &Schedule, host: &mut Effect<'_>) -> Result<(), Fault> {
        if !Self::current(state, s.id) {
            return Ok(());
        }
        let delay = team_progress_delay(
            s.interval,
            clock(host)? - s.budget.started,
            Self::limit(state, "maxDurationMs"),
        );
        let next = host("date", json!(delay))?;
        if let Some(active) = &mut state.borrow_mut().current {
            active.next = Some(next);
        }
        host("sleep", json!({"id":s.id,"delay":delay}))?;
        Ok(())
    }
}
