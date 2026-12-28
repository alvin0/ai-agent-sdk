//! A compaction that the application asks for is a run of its own. Its observer hears of
//! the run, the hooks and the end, and its report counts them.
use super::{Fault, JsonSession, Stamp, WireFault, encode, manual::Finished};
use crate::run_engine::{
    lifecycle_hooks::handled::Warning,
    observation::{
        Action, Correlation, SpanHandle,
        record::{Ended, Record},
        wave::Replies,
    },
    report::{Ledger, OperationTally, Status},
    session::observe,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Default)]
pub(in crate::run_engine::session) struct Manual {
    run: Option<Box<observe::Run>>,
    pub(super) ledger: Ledger,
    pub(super) hooks: OperationTally,
    /// How the preparation failed.
    pub(super) refused: Option<Status>,
    unheard: Vec<Vec<Record>>,
    warnings: Vec<Warning>,
    finished: Option<Box<Finished>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Opening {
    trace_id: String,
    observation: Option<observe::Start>,
    skills: Option<Refused>,
}

/// The list of the skills did not come, so there is no compaction.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Refused {
    aborted: bool,
    /// What an observer may read of the error.
    error: Option<Value>,
}

impl From<Refused> for Ended {
    fn from(refused: Refused) -> Self {
        Self {
            status: if refused.aborted {
                Status::Aborted
            } else {
                Status::Error
            },
            error: refused.error,
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum Step {
    Open(Box<Opening>),
    /// The observer answered, or it can hear of what happened since.
    Hear(Option<Replies>),
}

#[derive(Serialize)]
struct Wave<'a> {
    observe: &'a [Action],
    forget: &'a [SpanHandle],
}

#[derive(Serialize)]
struct Heard {
    root: Option<Correlation>,
    warnings: Vec<Warning>,
}

impl Manual {
    pub(super) fn observer(&mut self) -> Option<&mut observe::Run> {
        self.run.as_deref_mut()
    }

    /// Hear of the hooks of the application. `summarized` says that the model call is over.
    pub(super) fn hear(&mut self, waves: Vec<Vec<Record>>, summarized: bool) {
        if summarized {
            self.ledger.finish_model(0, None);
        }
        for record in waves.iter().flatten() {
            self.hooks.record(record.ended.status);
            if record.ended.status != Status::Success {
                self.ledger.fail(None);
            }
            self.warnings.extend(Warning::of(record));
        }
        self.unheard.extend(waves);
    }

    pub(super) fn finish(&mut self, finished: Finished, stamp: &Stamp) -> Result<Vec<Action>, WireFault> {
        let mut actions = self.tell(stamp)?;
        let report = finished.report(self, None)?;
        if let Some(run) = &mut self.run {
            for call in &finished.calls {
                run.merge_maintenance_model(call);
            }
            let ending = observe::run_end(finished.completed(), &report);
            let ending = (finished.terminal.status(), ending);
            let compaction = self.refused.is_none().then(|| finished.observed());
            actions.append(&mut run.end_manual(compaction, ending, stamp)?);
        }
        self.finished = Some(Box::new(finished));
        Ok(actions)
    }

    fn tell(&mut self, stamp: &Stamp) -> Result<Vec<Action>, WireFault> {
        let hooks = std::mem::take(&mut self.unheard);
        self.run.as_mut().map_or(Ok(Vec::new()), |run| run.tell(hooks, stamp))
    }

    fn step(&mut self, replies: Option<Replies>, stamp: &Stamp) -> Result<(Vec<Action>, Vec<SpanHandle>), WireFault> {
        match (replies, &mut self.run) {
            (Some(replies), Some(run)) => run.hear(replies, stamp),
            (Some(_), None) => Err(WireFault::Run(Fault::CompletionOrder)),
            (None, _) => Ok((self.tell(stamp)?, Vec::new())),
        }
    }
}

impl JsonSession {
    pub(super) fn step_operation(&mut self, (id, stamp): (&str, &Stamp), step: Step) -> Result<String, WireFault> {
        if self.active.is_some() {
            return Err(WireFault::Run(Fault::CompletionOrder));
        }
        let plan = (self.config.mode, self.config.max_turns);
        let (actions, forget) = match step {
            Step::Open(opening) => {
                let run = opening
                    .observation
                    .map(|start| Box::new(observe::Run::new(start, id, &opening.trace_id, stamp)));
                let skills = opening.skills.map(Ended::from);
                let operation = self.operation.insert(Box::new(Manual {
                    run,
                    refused: skills.as_ref().map(|ended| ended.status),
                    ..Manual::default()
                }));
                let skills = skills.unwrap_or_else(|| Status::Success.into());
                let run = operation.run.as_mut();
                let actions = run.map_or(Ok(Vec::new()), |run| run.open_manual(stamp, plan, skills))?;
                (actions, Vec::new())
            }
            Step::Hear(replies) => self.operation()?.step(replies, stamp)?,
        };
        self.answer_operation(&actions, &forget)
    }

    fn operation(&mut self) -> Result<&mut Manual, WireFault> {
        self.operation
            .as_deref_mut()
            .ok_or(WireFault::Run(Fault::CompletionOrder))
    }

    pub(super) fn answer_operation(&mut self, actions: &[Action], forget: &[SpanHandle]) -> Result<String, WireFault> {
        if !actions.is_empty() || !forget.is_empty() {
            return encode(&Wave {
                observe: actions,
                forget,
            });
        }
        let operation = self.operation()?;
        if let Some(mut finished) = operation.finished.take() {
            let delivery = operation.run.as_ref().map(|run| run.delivery());
            if let Some(delivery) = &delivery {
                finished.deliver(delivery);
            }
            let outcome = finished.outcome(operation, delivery);
            self.operation = None;
            return outcome;
        }
        encode(&Heard {
            root: operation.run.as_ref().and_then(|run| run.root_correlation()),
            warnings: std::mem::take(&mut operation.warnings),
        })
    }

    /// The summary call belongs to the run of the operation.
    pub(super) fn lend_summary_scope(
        &mut self,
        (id, stamp): (&str, &Stamp),
        packet: String,
    ) -> Result<String, WireFault> {
        let Some(operation) = &mut self.operation else {
            return Ok(packet);
        };
        let Some(run) = &mut operation.run else {
            return Ok(packet);
        };
        run.lend_provider((id, std::mem::take(&mut operation.unheard)), stamp, packet)
    }
}
