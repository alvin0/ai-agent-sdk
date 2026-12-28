//! Hooks that ended before the observer hears of them. The hooks of an application run
//! together, so their starts come first and then their ends.
use super::{Action, Fault, Name, Observation, Phase, SpanHandle, hooks::Hook};
use crate::run_engine::{FailureDiagnostic, report::Status, session::Stamp};
use serde_json::{Map, Value, json};

/// How a hook ended.
#[derive(Clone, Debug)]
pub(in crate::run_engine) struct Ended {
    pub(in crate::run_engine) status: Status,
    pub(in crate::run_engine) error: Option<Value>,
}

/// One hook with the time that it took. A hook without its own time ends as it is told.
#[derive(Clone, Debug)]
pub(in crate::run_engine) struct Record {
    pub(in crate::run_engine) hook: Hook,
    pub(in crate::run_engine) ended: Ended,
    pub(in crate::run_engine) window: Option<Box<(Stamp, Stamp)>>,
}

/// What an observer hears of the hooks of a run, in order.
#[derive(Debug)]
pub(in crate::run_engine) enum Note {
    /// A hook of the SDK itself starts. Nobody calls it, but other hooks may run inside it.
    Enter(Hook),
    /// Hooks of the application ran together.
    Ran(Vec<Record>),
    Leave(Ended),
}

/// The records whose start the observer knows.
pub(super) type Started = Vec<(SpanHandle, Record)>;

impl From<Status> for Ended {
    fn from(status: Status) -> Self {
        Self { status, error: None }
    }
}

impl Ended {
    /// A callback of the application threw.
    pub(in crate::run_engine) fn thrown(error: Option<&FailureDiagnostic>) -> Self {
        Self {
            status: Status::Error,
            error: error.map(FailureDiagnostic::data),
        }
    }

    pub(in crate::run_engine) fn code(&self) -> Option<&str> {
        self.error.as_ref()?.get("code")?.as_str()
    }

    /// What the last event of the hook says.
    pub(super) fn data(self) -> Map<String, Value> {
        self.error.map(|error| ("error".into(), error)).into_iter().collect()
    }
}

impl Record {
    pub(in crate::run_engine) fn implied(hook: Hook) -> Self {
        Self {
            hook,
            ended: Status::Success.into(),
            window: None,
        }
    }
}

impl Observation {
    pub(super) fn open_records(
        &mut self,
        (root, records): (SpanHandle, Vec<Record>),
        (stamp, actions): (&Stamp, &mut Vec<Action>),
    ) -> Result<Started, Fault> {
        let mut started = Vec::with_capacity(records.len());
        for record in records {
            let at = record.window.as_ref().map_or(stamp, |window| &window.0);
            let (span, action) = self.open(Name::Hook, (Some(root), Map::new()), at)?;
            actions.push(action);
            started.push((span, record));
        }
        Ok(started)
    }

    pub(super) fn start_records(&mut self, started: &Started, stamp: &Stamp) -> Result<Vec<Action>, Fault> {
        let mut events = Vec::with_capacity(started.len());
        for (span, record) in started {
            let at = record.window.as_ref().map_or(stamp, |window| &window.0);
            let data = Map::from_iter([("name".into(), json!(record.hook.name()))]);
            events.push((self.event(*span, (Phase::Start, at), data)?, false));
        }
        self.capture(events)
    }

    pub(super) fn end_records(
        &mut self,
        started: Started,
        (stamp, actions): (&Stamp, &mut Vec<Action>),
    ) -> Result<(), Fault> {
        let windows: Vec<_> = started.iter().map(|(_, record)| record.window.clone()).collect();
        let ended = started.into_iter().zip(&windows).map(|((span, record), window)| {
            let at = window.as_ref().map_or(stamp, |window| &window.1);
            ((span, record.ended.status, record.ended.data(), false), at)
        });
        self.close_each(ended.collect(), actions)
    }
}
