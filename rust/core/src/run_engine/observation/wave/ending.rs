//! Observe the end of a turn and of its run.
use super::{Action, Data, Fault, Observation, SpanHandle, Stamp, Status, Transition, Wave, fields};
use crate::run_engine::{
    BrokeOff, FailureDiagnostic, Outcome, Reason,
    observation::record::{Ended, Note, Record},
};
use serde_json::json;

impl Reason {
    /// How a turn that ended with this reason counts.
    pub(in crate::run_engine) fn status(&self) -> Status {
        match self {
            Self::Aborted => Status::Aborted,
            _ if self.name() == "error" => Status::Error,
            _ => Status::Success,
        }
    }
}

impl Outcome {
    /// What the last event of the turn says. A turn that a callback broke off has no reason.
    pub(in crate::run_engine) fn turn_end(&self, thrown: Option<&FailureDiagnostic>, status: Status) -> (Status, Data) {
        let (reason, thrown) = match &self.broke_off {
            Some(BrokeOff::Thrown(error)) => (&self.reason, Some(error)),
            Some(BrokeOff::Ended(reason)) => (reason, None),
            None => (&self.reason, thrown),
        };
        let full = match reason {
            Reason::HistoryLimit { message } => Some(FailureDiagnostic::full(message)),
            _ => None,
        };
        if let Some(error) = thrown.or(full.as_ref()) {
            return (status, Data::from_iter([("error".into(), error.data())]));
        }
        let mut data = fields(json!({
            "reason": reason.name(), "steps": self.steps, "toolCalls": self.tool_calls,
        }));
        if let Reason::Error { failure } = reason {
            data.insert("error".into(), failure.observed());
        }
        (reason.status(), data)
    }
}

impl Wave {
    /// The run ends before its turn. A run that inspects its input has its skills already.
    pub(in crate::run_engine) fn refuse(
        &mut self,
        hooks: Vec<Vec<Record>>,
        skills: bool,
        (status, data): (Status, Data),
    ) {
        self.hear_hooks(hooks);
        if skills {
            self.enqueue_skills(Status::Success.into());
        }
        self.next.push_back(Transition::EndRun { status, data });
    }

    pub(in crate::run_engine) fn hear_hooks(&mut self, hooks: Vec<Vec<Record>>) {
        self.enqueue_notes(hooks.into_iter().map(Note::Ran).collect());
    }

    pub(in crate::run_engine) fn finish(
        &mut self,
        (outcome, thrown, cut_off): (&Outcome, Option<&FailureDiagnostic>, Option<&FailureDiagnostic>),
        status: Status,
        data: Data,
    ) {
        if self.hook.as_ref().is_some_and(|(_, span)| span.is_some()) {
            let error = match &outcome.broke_off {
                Some(BrokeOff::Thrown(error)) => Some(error),
                _ => cut_off.filter(|_| status == Status::Aborted),
            };
            let error = error.map(FailureDiagnostic::data);
            self.close_hook(Ended { status, error });
        }
        self.close_unsettled_maintenance(status);
        self.end_turn(outcome.turn_end(thrown, status));
        self.next.push_back(Transition::AbandonTools);
        let status = outcome.reported(status);
        self.next.push_back(Transition::EndRun { status, data });
    }

    pub(super) fn end_turn(&mut self, (status, data): (Status, Data)) {
        self.enqueue_completed_tools();
        if std::mem::take(&mut self.turn_admitted) {
            self.next.push_back(Transition::EndTurn { status, data });
        }
    }

    /// Nothing says how a call ends whose permission the run still waited for.
    pub(super) fn abandon_tools(
        &mut self,
        observer: &mut Observation,
        (stamp, actions): (&Stamp, &mut Vec<Action>),
    ) -> Result<(), Fault> {
        let mut closed = Vec::new();
        for (_, span) in std::mem::take(&mut self.tools) {
            let error = missing_end(observer, span)?;
            closed.push((span, Status::Unknown, error, false));
        }
        observer.close_batch(closed, stamp, actions)
    }
}

fn missing_end(observer: &Observation, span: SpanHandle) -> Result<Data, Fault> {
    let id = observer.correlation(span)?.span_id();
    Ok(fields(json!({ "error": {
        "type": "AgentAccountingError",
        "message": format!("tool operation '{id}' closed without a terminal event"),
        "code": "OPERATION_TERMINAL_MISSING",
    }})))
}
