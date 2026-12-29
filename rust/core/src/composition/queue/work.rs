//! Runtime queue scheduler. Only checkpoint objects and timers are owned by the host.
mod batches;
mod reports;
use super::{Entries, Entry, Limits, entries::Kind};
use crate::{
    delivery::{DeliveryQueueBudget, InvalidDeliveryBudget, pacing::Pause, scheduler},
    leaf::constants::{DRAIN_BATCHES_PER_STEP, DRAIN_SHED_PRESSURE},
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::{BTreeSet, HashMap, HashSet};

type ResultOf<T = Value> = Result<T, InvalidDeliveryBudget>;
type View<'a> = (&'a Entries, &'a DeliveryQueueBudget, bool);

#[derive(Deserialize)]
struct Registration {
    requirement: String,
    boundary: String,
}

#[derive(Default)]
struct Health {
    exported: u64,
    failures: u64,
    timeouts: u64,
    required_failure: bool,
    last: Option<String>,
}

#[derive(Default)]
struct Round {
    targets: Vec<u64>,
    finished: HashSet<u64>,
    failed: bool,
    background: bool,
    failures: BTreeSet<usize>,
    deadline: f64,
    timed_out: bool,
    incomplete: bool,
    step_incomplete: bool,
    progressed: bool,
}

struct Task {
    key: u64,
    items: Vec<Entry>,
}

pub(super) struct Worker {
    limits: Limits,
    exporters: Vec<Registration>,
    paused: HashMap<usize, Pause>,
    tasks: Vec<Task>,
    pending: HashMap<u64, BTreeSet<usize>>,
    rounds: HashMap<u64, Round>,
    next: u64,
    health: Health,
    sealed: bool,
    more: bool,
}

fn number(input: &Value, key: &str) -> f64 {
    input.get(key).and_then(Value::as_f64).unwrap_or(f64::NAN)
}

fn key(input: &Value) -> ResultOf<u64> {
    input.get("key").and_then(Value::as_u64).ok_or(InvalidDeliveryBudget)
}

fn flag(input: &Value, name: &str) -> bool {
    input.get(name).is_some_and(|value| value == true)
}

impl Worker {
    pub(super) fn new(limits: Limits) -> Self {
        Self {
            limits,
            exporters: Vec::new(),
            paused: HashMap::new(),
            tasks: Vec::new(),
            pending: HashMap::new(),
            rounds: HashMap::new(),
            next: 0,
            health: Health::default(),
            sealed: false,
            more: false,
        }
    }

    fn enabled(&self, closed: bool, resources_closed: bool) -> bool {
        !closed && !self.sealed && !resources_closed && !self.exporters.is_empty()
    }

    // No paused exporter means neither eligibility nor wakeup depends on the sampled clock.
    pub(super) fn immediate_backlog(&self, budget: &DeliveryQueueBudget, closed: bool) -> Option<bool> {
        if !self.enabled(closed, false) || !self.paused.is_empty() {
            return None;
        }
        Some(self.backlog(budget, (0.0, false), false))
    }

    pub(super) fn command(&mut self, op: &str, input: &Value, view: View<'_>) -> ResultOf {
        let (entries, budget, closed) = view;
        let pressure = budget.under_pressure(DRAIN_SHED_PRESSURE);
        let now = number(input, "now");
        match op {
            "open" => {
                self.exporters = serde_json::from_value(input.clone()).map_err(|_| InvalidDeliveryBudget)?;
                Ok(Value::Null)
            }
            "health" => self.health.snapshot(),
            "seal" => Ok(json!(!std::mem::replace(&mut self.sealed, true))),
            "canDrain" => Ok(json!(self.enabled(closed, flag(input, "closed")))),
            "backlog" => Ok(json!(self.backlog(budget, (now, pressure), flag(input, "force")))),
            "wake" => Ok(self.wake(budget, now)),
            "step" => self.step(entries, now, pressure),
            "issue" => self.issue(entries, input),
            "begin" => self.begin(entries, input),
            "assign" => self.assign(entries, input),
            "order" => self.order(input),
            "yield" => Ok(json!(self.round(input)?.deadline <= now || flag(input, "yield"))),
            "defer" => self.defer(input),
            "settle" => self.settle(input, pressure),
            "stamp" => {
                self.health.last = input.as_str().map(str::to_owned);
                Ok(Value::Null)
            }
            "pause" => self.pause(input),
            "report" => self.report(input),
            "release" => {
                self.rounds.remove(&key(input)?);
                Ok(Value::Null)
            }
            _ => Err(InvalidDeliveryBudget),
        }
    }

    fn round(&self, input: &Value) -> ResultOf<&Round> {
        self.rounds.get(&key(input)?).ok_or(InvalidDeliveryBudget)
    }

    fn eligible(&self, index: usize, now: f64, pressure: bool) -> bool {
        !self.paused.get(&index).is_some_and(|state| now < state.until) || self.shed(index, pressure)
    }

    fn shed(&self, index: usize, pressure: bool) -> bool {
        pressure
            && self.paused.get(&index).is_some_and(Pause::down)
            && self
                .exporters
                .get(index)
                .is_some_and(|row| row.requirement == "best-effort")
    }

    fn backlog(&self, budget: &DeliveryQueueBudget, (now, pressure): (f64, bool), force: bool) -> bool {
        let backlog = if force {
            !budget.has_no_backlog()
        } else {
            budget.has_batch_backlog()
        };
        let eligible = |index| self.eligible(index, now, pressure);
        if !(0..self.exporters.len()).any(eligible) {
            return false;
        }
        backlog || (!self.tasks.is_empty() && (self.more || self.paused.keys().copied().any(eligible)))
    }

    fn wake(&self, budget: &DeliveryQueueBudget, now: f64) -> Value {
        if self.tasks.is_empty() && budget.has_no_backlog() {
            return Value::Null;
        }
        json!(
            self.paused
                .values()
                .map(|p| p.until)
                .filter(|time| *time > now)
                .reduce(f64::min)
        )
    }

    fn step(&mut self, entries: &Entries, now: f64, pressure: bool) -> ResultOf {
        let limit = self.limits.max_batch_events * f64::from(DRAIN_BATCHES_PER_STEP);
        let eligible = |entry: &Entry| {
            self.pending
                .get(&entry.ordinal)
                .is_some_and(|indices| indices.iter().any(|&index| self.eligible(index, now, pressure)))
        };
        let mut targets = Vec::new();
        let mut more = false;
        for task in &self.tasks {
            if !task.items.iter().any(eligible) {
                continue;
            }
            if u32::try_from(targets.len()).map_or(f64::INFINITY, f64::from) >= limit {
                more = true;
                break;
            }
            targets.extend(task.items.iter().map(|row| row.ordinal));
        }
        self.more = more;
        targets.extend(entries.selected(Some(limit), true));
        if targets.is_empty() {
            return Ok(Value::Null);
        }
        self.reserve(targets, true)
    }

    fn issue(&mut self, entries: &Entries, input: &Value) -> ResultOf {
        let targets = match input.get("run").and_then(Value::as_str) {
            Some(id) => entries.run(id, input.get("through").and_then(Value::as_f64)),
            None => entries.selected(None, false),
        };
        self.reserve(targets, false)
    }

    fn reserve(&mut self, targets: Vec<u64>, background: bool) -> ResultOf {
        self.next = self.next.checked_add(1).ok_or(InvalidDeliveryBudget)?;
        self.rounds.insert(
            self.next,
            Round {
                targets,
                background,
                ..Round::default()
            },
        );
        Ok(json!(self.next))
    }

    fn defer(&self, input: &Value) -> ResultOf {
        let round = self.round(input)?;
        let index = input
            .get("index")
            .and_then(Value::as_u64)
            .and_then(|v| usize::try_from(v).ok())
            .ok_or(InvalidDeliveryBudget)?;
        let now = number(input, "now");
        Ok(json!(
            round.failures.contains(&index)
                || self.paused.get(&index).is_some_and(|p| now < p.until)
                || now >= round.deadline
        ))
    }

    fn pause(&mut self, input: &Value) -> ResultOf {
        let round = self.rounds.get(&key(input)?).ok_or(InvalidDeliveryBudget)?;
        if round.background && flag(input, "remaining") {
            self.more = true;
        }
        for index in &round.failures {
            self.paused.entry(*index).or_default().fail(number(input, "now"));
        }
        Ok(Value::Null)
    }
}
