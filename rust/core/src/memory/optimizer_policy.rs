//! Optimizer admission and visible ranges. Wire values are consumed only by the dispatch helpers.
use super::archive::{ContextMilestone, ContextOptimizerOptions};
use crate::run_engine::agent::Error;
use crate::{
    accounting::is_safe_integer,
    io::bridge::policy::{Effect, Fault},
    js_json_utf16::text_size,
};
use serde_json::{Map, Value, json};
use std::collections::HashSet;

/// Evaluate one synchronous call from the binding.
pub fn dispatch(operation: &str, input: &Value, host: &mut Effect<'_>) -> Result<Value, Fault> {
    match operation {
        "optimizerConfig" => config(host),
        "optimizerBegin" => begin(input, host),
        "optimizerMilestone" => milestone(input),
        "optimizerTargets" => Ok(targets(input)),
        "optimizerBalanced" => Ok(json!(balanced(
            strings(input.get("calls")),
            strings(input.get("results"))
        ))),
        _ => Err(Fault::new("TypeError", "Unknown context optimizer operation")),
    }
}

fn positive(value: f64, name: &str) -> Result<(), Fault> {
    if value < 1.0 || !is_safe_integer(value) {
        return Err(Fault::new(
            "RangeError",
            format!("{name} must be a positive safe integer"),
        ));
    }
    if name == "summaryBytes" && value < 256.0 {
        return Err(Fault::new("RangeError", "summaryBytes must be at least 256"));
    }
    Ok(())
}

impl ContextOptimizerOptions {
    /// Check positive bounds and the 256 byte summary minimum. Default values always pass.
    pub fn validate(self) -> Result<(), Error> {
        for (name, _, value) in self.limits() {
            positive(f64::from(value), name).map_err(|e| Error::config(e.message))?;
        }
        Ok(())
    }
}

fn config(host: &mut Effect<'_>) -> Result<Value, Fault> {
    let mut config = Map::new();
    for (name, field, default) in ContextOptimizerOptions::default().limits() {
        let supplied = host(name, Value::Null)?;
        let value = if supplied.is_null() {
            f64::from(default)
        } else {
            supplied.as_f64().unwrap_or(f64::NAN)
        };
        positive(value, name)?;
        config.insert(field.into(), json!(value));
    }
    Ok(Value::Object(config))
}

pub(super) fn admission<T: PartialEq, E>(
    disposed: bool,
    active: bool,
    owner: Option<&T>,
    identify: impl FnOnce() -> Result<T, E>,
) -> Result<Result<Option<T>, &'static str>, E> {
    if disposed {
        return Ok(Ok(None));
    }
    if active {
        return Ok(Err(
            "Context optimizer already has a prepare in flight; use one controller per session.",
        ));
    }
    let identity = identify()?;
    if owner.is_some_and(|scope| *scope != identity) {
        return Ok(Err(
            "Context optimizer belongs to a different history; create a fresh controller after reset/resume.",
        ));
    }
    Ok(Ok(Some(identity)))
}

fn flag(input: &Value, name: &str) -> bool {
    input.get(name).and_then(Value::as_bool) == Some(true)
}

fn begin(input: &Value, host: &mut Effect<'_>) -> Result<Value, Fault> {
    let result = admission(
        flag(input, "disposed"),
        flag(input, "active"),
        input.get("scope"),
        || host("identity", Value::Null),
    )?;
    Ok(match result {
        Ok(None) => json!({"kind":"disposed"}),
        Ok(Some(id)) => json!({"kind":"begin","scope":id}),
        Err(reason) => json!({"kind":"reject","reason":reason}),
    })
}

struct Proposal<'a> {
    id: &'a str,
    summary: &'a str,
    through: f64,
    turns: f64,
    cost: f64,
    rate: f64,
    bytes: fn(&str) -> usize,
}

impl Proposal<'_> {
    fn check(&self, disposed: bool, full: bool, duplicate: bool) -> Result<(), Fault> {
        if disposed {
            return Err(Fault::new("Error", "context optimizer is disposed"));
        }
        if full {
            return Err(Fault::new("RangeError", "context optimizer milestone capacity reached"));
        }
        if duplicate
            || [self.id, self.summary]
                .into_iter()
                .any(|s| crate::provider_http::policy::js_trim(s).is_empty())
        {
            return Err(Fault::new(
                "TypeError",
                "milestone requires a unique id and non-empty summary",
            ));
        }
        if (self.bytes)(self.id) > 128 || (self.bytes)(self.summary) > 8192 {
            return Err(Fault::new("RangeError", "milestone id/summary exceeds 128/8192 bytes"));
        }
        positive(self.through, "throughSeq")?;
        positive(self.turns, "remainingTurns")?;
        if !self.cost.is_finite() || self.cost < 0.0 || !self.rate.is_finite() || self.rate <= 0.0 {
            return Err(Fault::new(
                "RangeError",
                "milestone costs must be finite and non-negative; token cost must be positive",
            ));
        }
        Ok(())
    }
}

impl ContextMilestone {
    /// Validate this milestone in isolation. Uniqueness and capacity are checked at submission.
    pub fn validate(&self) -> Result<(), Error> {
        self.check(false, false, false).map_err(|e| Error::config(e.message))
    }

    pub(super) fn check(&self, disposed: bool, full: bool, duplicate: bool) -> Result<(), Fault> {
        Proposal {
            id: &self.id,
            summary: &self.summary,
            through: f64::from(self.through_seq),
            turns: f64::from(self.remaining_turns),
            cost: self.compaction_cost,
            rate: self.history_token_cost.unwrap_or(1.0),
            bytes: str::len,
        }
        .check(disposed, full, duplicate)
    }
}

fn milestone(input: &Value) -> Result<Value, Fault> {
    let item = input.get("milestone").unwrap_or(&Value::Null);
    let number = |key| item.get(key).and_then(Value::as_f64).unwrap_or(f64::NAN);
    let rate = match item.get("historyTokenCost") {
        Some(Value::Bool(false)) => f64::NAN,
        other => other.and_then(Value::as_f64).unwrap_or(1.0),
    };
    let full = input.get("size").and_then(Value::as_u64) >= input.get("max").and_then(Value::as_u64);
    Proposal {
        id: text(item, "id"),
        summary: text(item, "summary"),
        through: number("throughSeq"),
        turns: number("remainingTurns"),
        cost: number("compactionCost"),
        rate,
        bytes: |s| text_size(s).1,
    }
    .check(flag(input, "disposed"), full, flag(input, "duplicate"))?;
    Ok(Value::Null)
}

pub(super) struct Range {
    pub through: u64,
    pub completed: u64,
    pub last: u64,
}

impl Range {
    pub(super) fn pick<'a>(
        &self,
        surface: impl Iterator<Item = Option<(u64, &'a str, bool)>>,
        visible: &HashSet<&str>,
        covered: &HashSet<&str>,
    ) -> Option<Vec<&'a str>> {
        if self.through > self.last {
            return None;
        }
        let mut chosen = Vec::new();
        for (seq, id, app) in surface.skip(1).flatten() {
            if seq <= self.completed || seq > self.through || app || !visible.contains(id) {
                continue;
            }
            if covered.contains(id) {
                return None;
            }
            chosen.push(id);
        }
        (!chosen.is_empty()).then_some(chosen)
    }
}

pub(super) fn targets(input: &Value) -> Value {
    let field = |key: &str| input.get(key).and_then(Value::as_u64).unwrap_or_default();
    let range = Range {
        through: field("through"),
        completed: field("completedThrough"),
        last: field("last"),
    };
    let surface = input
        .get("surface")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(|row| {
            Some((
                row.get(0).and_then(Value::as_u64).unwrap_or_default(),
                row.get(1)?.as_str()?,
                row.get(2).and_then(Value::as_bool) == Some(true),
            ))
        });
    json!(range.pick(surface, &strings(input.get("visible")), &strings(input.get("covered"))))
}

pub(super) fn balanced(calls: HashSet<&str>, results: HashSet<&str>) -> bool {
    calls == results
}

fn strings(input: Option<&Value>) -> HashSet<&str> {
    input
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect()
}

fn text<'a>(value: &'a Value, key: &str) -> &'a str {
    value.get(key).and_then(Value::as_str).unwrap_or_default()
}

/// The application always runs first. A rejected step skips projection and failed persistence skips exposure.
pub(crate) async fn after_application<T, E, O, Fut>(
    result: Result<T, E>,
    skip: impl FnOnce(&T) -> Result<bool, E>,
    proceed: O,
) -> Result<T, E>
where
    O: FnOnce(T) -> Fut,
    Fut: Future<Output = Result<T, E>>,
{
    let decision = result?;
    if skip(&decision)? {
        return Ok(decision);
    }
    proceed(decision).await
}

/// Observe before archiving. Disposal restores the original request, abort propagates a failure.
pub(crate) async fn prepare<T, E, Fut>(
    observations: impl Future<Output = Result<T, E>>,
    milestones: impl FnOnce(T) -> Fut,
    disposed: impl Fn() -> Result<bool, E>,
    signal: impl Fn() -> Result<(), E>,
) -> Result<Option<T>, E>
where
    Fut: Future<Output = Result<T, E>>,
{
    let observed = observations.await?;
    if disposed()? {
        return Ok(None);
    }
    signal()?;
    let projected = milestones(observed).await?;
    if disposed()? {
        return Ok(None);
    }
    signal()?;
    Ok(Some(projected))
}
