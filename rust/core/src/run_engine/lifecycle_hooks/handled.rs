//! What the report, the observer and the log of a run hear about one hook of the application.
use super::{Event, Registration};
use crate::run_engine::{
    AgentRun,
    failure_span::Diagnostic,
    observation::{
        hooks::Hook,
        record::{Ended, Note, Record},
    },
    report::Status,
    session::Stamp,
};
use serde::Serialize;
use serde_json::json;

/// A hook that ran, under the name that the application knows.
pub(super) struct Handler {
    name: std::sync::Arc<str>,
    window: Option<Box<(Stamp, Stamp)>>,
}

impl Handler {
    /// A hook without an id gets its position among the hooks of the event.
    pub(super) fn new(item: &Registration, index: usize, window: Option<Box<(Stamp, Stamp)>>) -> Self {
        let name = item
            .label
            .as_deref()
            .map_or_else(|| format!("{}#{index}", item.event.name()).into(), Into::into);
        Self { name, window }
    }

    /// The hooks of an event whose input nobody could copy.
    pub(super) fn unnamed(event: Event) -> Self {
        Self {
            name: event.name().into(),
            window: None,
        }
    }

    pub(super) fn name(&self) -> &str {
        &self.name
    }

    pub(super) fn done(self) -> Record {
        Record {
            window: self.window,
            ..Record::implied(Hook::Lifecycle(self.name))
        }
    }

    pub(super) fn failed(self, status: Status, message: &str) -> Record {
        Record {
            ended: Ended {
                status,
                error: Some(json!({ "type": "Error", "message": message })),
            },
            ..self.done()
        }
    }

    pub(super) fn cancelled(self) -> Record {
        self.failed(Status::Aborted, "hook cancelled")
    }
}

/// The hooks that somebody outside the run still has to hear of.
#[derive(Default)]
pub(in crate::run_engine) struct Told {
    /// Somebody observes the run.
    pub(in crate::run_engine) observed: bool,
    /// The error of a callback that the caller cut off.
    pub(in crate::run_engine) cut_off: Option<Diagnostic>,
    /// The caller aborted the run before an error of a callback ended it.
    pub(in crate::run_engine) aborted: bool,
    /// A callback of the turn threw behind the abort. Its error ends the run in place of the abort.
    pub(in crate::run_engine) threw_late: bool,
    notes: Vec<Note>,
    /// How many hooks of the SDK itself followed what this step adds to the history.
    pub(in crate::run_engine) implied: u32,
    /// How the hook of the SDK itself ends that is open.
    around: Option<Ended>,
    /// Hooks inside a hook that the host called ended it like this.
    broken: Option<Ended>,
    /// How the hook around a compaction ended.
    pub(in crate::run_engine) maintained: Option<Ended>,
    warnings: Vec<Warning>,
}

/// What an observer hears with one step.
#[derive(Default)]
pub(in crate::run_engine) struct Heard {
    pub(in crate::run_engine) notes: Vec<Note>,
    /// Hooks of the application still run inside the last hook of the SDK.
    pub(in crate::run_engine) running: bool,
    pub(in crate::run_engine) broken: Option<Ended>,
    pub(in crate::run_engine) maintained: Option<Ended>,
    /// The turn is over, and the run goes on to store its memory.
    pub(in crate::run_engine) stored: Option<(Status, crate::run_engine::observation::wave::Data)>,
}

/// A failed hook as the log of the run tells it.
#[derive(Clone, Debug, Serialize)]
pub(in crate::run_engine) struct Warning {
    name: std::sync::Arc<str>,
    message: String,
}

impl Told {
    pub(in crate::run_engine) fn hear(&mut self, records: Vec<Record>) {
        for record in &records {
            self.warnings.extend(Warning::of(record));
        }
        if self.observed && !records.is_empty() {
            self.notes.push(Note::Ran(records));
        }
    }

    /// Hear of a hook of the SDK itself. How it ends depends on the hooks inside it.
    pub(in crate::run_engine) fn imply(&mut self, hook: Hook) {
        self.implied += u32::from(hook != Hook::RequestError);
        if self.observed {
            self.settle_around();
            self.notes.push(Note::Enter(hook));
            self.around = Some(Status::Success.into());
        }
    }

    /// The run broke off before its last hook.
    pub(in crate::run_engine) fn withdraw(&mut self) {
        if self.around.take().is_some() {
            self.notes.pop();
        }
    }

    /// The hook of the SDK ended with the hooks inside it.
    pub(in crate::run_engine) fn break_around(&mut self, status: Status, error: serde_json::Value) {
        let ended = Ended {
            status,
            error: Some(error),
        };
        match &mut self.around {
            Some(around) => *around = ended,
            None => self.broken = Some(ended),
        }
    }

    /// Hear of a hook of the SDK itself that the caller cut off.
    pub(in crate::run_engine) fn imply_cut_off(&mut self, hook: Hook) {
        self.imply(hook);
        self.cut_off_around();
    }

    pub(super) fn cut_off_around(&mut self) {
        let error = self.cut_off.as_ref().map(Diagnostic::data);
        self.break_around(Status::Aborted, error.unwrap_or_default());
    }

    fn settle_around(&mut self) {
        self.notes.extend(self.around.take().map(Note::Leave));
    }

    pub(in crate::run_engine) fn heard(&mut self, running: bool) -> Heard {
        if !running {
            self.settle_around();
        }
        Heard {
            notes: std::mem::take(&mut self.notes),
            running,
            broken: self.broken.take(),
            maintained: self.maintained.take(),
            stored: None,
        }
    }

    /// What happened inside the open hook until now.
    pub(in crate::run_engine) fn take_notes(&mut self) -> Vec<Note> {
        std::mem::take(&mut self.notes)
    }

    pub(in crate::run_engine) fn take_warnings(&mut self) -> Vec<Warning> {
        std::mem::take(&mut self.warnings)
    }
}

impl Warning {
    /// A hook that the caller cut off is no reason for a warning.
    pub(in crate::run_engine) fn of(record: &Record) -> Option<Self> {
        let error = record.ended.error.as_ref()?;
        let Hook::Lifecycle(name) = &record.hook else {
            return None;
        };
        matches!(record.ended.status, Status::Error).then(|| Self {
            name: std::sync::Arc::clone(name),
            message: error
                .get("message")
                .and_then(serde_json::Value::as_str)
                .unwrap_or_default()
                .into(),
        })
    }
}

impl AgentRun {
    /// Count the hooks of the application that ended.
    pub(in crate::run_engine) fn account_hooks(&mut self, waves: Vec<Vec<Record>>) {
        for wave in waves {
            let failed = wave.iter().filter(|record| record.ended.status != Status::Success);
            for _ in failed {
                self.ledger.fail(None);
            }
            for record in &wave {
                self.tallies.hooks.record(record.ended.status);
            }
            self.told.hear(wave);
        }
    }
}
