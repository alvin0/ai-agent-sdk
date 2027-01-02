use crate::model::Message;
use crate::run_engine::{AgentRun, Fault, HistoryEvent, Phase, Reason, Step};
use crate::session::{PendingInput, SessionInputAdmission};
use serde_json::Value;
use std::sync::Arc;

#[derive(Default)]
pub(in crate::run_engine) struct Queue {
    admission: SessionInputAdmission,
    pub(super) setup: Option<super::abort_moment::Setup>,
    entries: Vec<Arc<Message>>,
    row_bytes: Vec<u64>,
    bytes: u64,
    pub(super) team_lead: bool,
    team_waits: bool,
    team_meets: bool,
    /// The consumer of the events can add input or stop the run at each event.
    pub(in crate::run_engine) consumer: bool,
    /// The run is a direct turn. It goes on only after the consumer took an event.
    pub(in crate::run_engine) awaited: bool,
    /// The input of the next request is complete. What comes now waits for the request behind it.
    pub(in crate::run_engine) late: bool,
    /// The last reply called no tools and nothing answered its end, so its round is still open.
    pub(in crate::run_engine) open: bool,
}

/// A place where a run takes the input of its team before it goes on.
pub(in crate::run_engine) enum Door {
    Request,
    TurnEnd {
        reason: Reason,
        previous_history: usize,
        can_continue: bool,
    },
}

impl Queue {
    pub(in crate::run_engine) fn append(
        &mut self,
        message: Arc<Message>,
        charged_bytes: u64,
        seq: u64,
    ) -> Result<(), Fault> {
        let row = charged_bytes
            .checked_sub(digits(seq))
            .ok_or(Fault::InvalidInputMessage)?;
        self.bytes = self.bytes.checked_add(charged_bytes).ok_or(Fault::IdExhausted)?;
        self.row_bytes.push(row);
        self.admission.record_queued(extends_round(&message));
        self.entries.push(message);
        Ok(())
    }

    pub(in crate::run_engine) fn count(&self) -> usize {
        self.entries.len()
    }

    pub(in crate::run_engine) fn bytes(&self) -> u64 {
        self.bytes
    }

    pub(in crate::run_engine) fn entries(&self) -> &[Arc<Message>] {
        &self.entries
    }

    pub(in crate::run_engine) fn row_sizes(&self, start: u64) -> impl Iterator<Item = u64> + '_ {
        self.row_bytes
            .iter()
            .zip(start..)
            .map(|(payload, seq)| payload.saturating_add(digits(seq)))
    }

    pub(in crate::run_engine) fn extending(&self) -> bool {
        !self.late && self.admission.pending() == PendingInput::Extending
    }

    /// Whether the team stops the run before its turn ends.
    pub(in crate::run_engine) fn team_listens(&self) -> bool {
        self.team_waits || self.team_meets
    }

    pub(in crate::run_engine) fn clear(&mut self) {
        self.entries.clear();
        self.row_bytes.clear();
        self.bytes = 0;
        self.admission.clear_queued();
    }
}

impl AgentRun {
    pub(super) fn input_is_parked(&self) -> bool {
        if let Phase::InspectPrompt(pending) = &self.phase {
            return pending.projecting();
        }
        if matches!(self.phase, Phase::BeforeStep(_)) {
            return self.injected.open;
        }
        matches!(
            self.phase,
            Phase::Model(_)
                | Phase::ModelCheckpoint(_)
                | Phase::RequestRetry(_)
                | Phase::CaptureCatalog(_)
                | Phase::TerminalGate(_)
                | Phase::LifecycleStop(_)
                | Phase::TeamInput(Door::TurnEnd { .. })
                | Phase::Listening(_)
                | Phase::Tools(_)
                | Phase::ScheduledTools(_)
                // Direct history writes inside the hook precede the next drain of queued inputs.
                | Phase::AfterToolBatch(_)
        )
    }

    /// The team has input for this run, so the run stops at its next door. A run that
    /// meets its team stops before it ends in any case.
    pub(super) fn expect_team_input(&mut self, waits: bool, meets: bool) {
        self.injected.team_lead = true;
        self.injected.team_waits = waits;
        self.injected.team_meets = meets;
    }

    /// Whether the turn that stopped at its end can continue.
    pub(super) fn ending_door(&self) -> Option<bool> {
        match self.phase {
            Phase::TeamInput(Door::TurnEnd { can_continue, .. }) => Some(can_continue),
            _ => None,
        }
    }

    /// The budget that ended the turn, while the run waits at its end.
    pub(super) fn ending_budget(&self) -> Option<&'static str> {
        match &self.phase {
            Phase::TeamInput(Door::TurnEnd { reason, .. }) => reason.budget(),
            _ => None,
        }
    }

    pub(super) fn takes_team_input(&self) -> bool {
        matches!(self.phase, Phase::TeamInput(_))
    }

    pub(super) fn stop_before_request(&mut self) -> bool {
        let stops = std::mem::take(&mut self.injected.team_waits);
        if stops {
            self.phase = Phase::TeamInput(Door::Request);
        }
        stops
    }

    pub(super) fn close_turn(&mut self, step: &mut Step, reason: Reason, can_continue: bool) -> Result<(), Fault> {
        let takes = std::mem::take(&mut self.injected.team_waits) && can_continue;
        let meets = std::mem::take(&mut self.injected.team_meets) && !matches!(reason, Reason::Aborted);
        if takes || meets {
            self.phase = Phase::TeamInput(Door::TurnEnd {
                reason,
                previous_history: self.history.len(),
                can_continue,
            });
            return Ok(());
        }
        self.after_turn_end(step, reason, (can_continue, false))
    }

    fn resume_after_input(&mut self, step: &mut Step, answered: bool) -> Result<(), Fault> {
        if answered {
            self.next_model(step)
        } else {
            self.continue_with_input(step)
        }
    }

    pub(super) fn leave_door(&mut self, mut step: Step) -> Result<Step, Fault> {
        match std::mem::replace(&mut self.phase, Phase::Ready) {
            Phase::TeamInput(Door::Request) => self.begin_work_step(&mut step)?,
            Phase::TeamInput(Door::TurnEnd {
                reason,
                previous_history,
                can_continue,
            }) => {
                // Behind a message that already waits, the input of the team waits too.
                let answered = self.history.len() > previous_history;
                if !can_continue || !(answered || self.injected.extending()) {
                    self.after_turn_end(&mut step, reason, (can_continue, false))?;
                } else if !self.deep_follow_up(&mut step, &reason, true)? {
                    self.resume_after_input(&mut step, answered)?;
                }
            }
            _ => return Err(Fault::CompletionKind),
        }
        self.publish_with_notices(step)
    }

    /// Whether the run waits for its host between the end of a round and the next request.
    pub(super) fn waits_before_request(&self) -> bool {
        let maintains = self
            .maintenance
            .as_ref()
            .is_some_and(super::maintenance_rounds::Maintenance::is_auto);
        (maintains && self.history.len() > 1)
            || self.lifecycle.is_some()
            || self.context.is_some()
            || self.resolve_program_contexts
    }

    pub(super) fn project_injected(&mut self, step: &mut Step) {
        if self.injected.entries.is_empty() || step.injected.is_some() {
            return;
        }
        let start = step.history.len();
        for message in &self.injected.entries {
            step.history.push(HistoryEvent::User {
                message: message.clone(),
            });
            self.history.push(message.clone());
        }
        step.injected = Some(start..step.history.len());
    }
}

fn digits(seq: u64) -> u64 {
    seq.checked_ilog10().map_or(1, |power| u64::from(power) + 1)
}

pub(super) fn from_user(message: &Message) -> bool {
    message
        .extra
        .get("source")
        .and_then(|source| source.get("kind"))
        .and_then(Value::as_str)
        == Some("user")
}

fn extends_round(message: &Message) -> bool {
    let Some(source) = message.extra.get("source") else {
        return false;
    };
    match source.get("kind").and_then(Value::as_str) {
        Some("user") => true,
        Some("app") => crate::team::coordination::managed_producer(source.get("producer").and_then(Value::as_str)),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::Queue;
    use crate::model::{ExtraFields, Message};
    use crate::run_engine::{AgentRun, Fault, Step};
    use serde_json::{Value, json};

    fn message(source: Value) -> std::sync::Arc<Message> {
        std::sync::Arc::new(Message {
            role: "user".into(),
            content: Vec::new(),
            extra: ExtraFields::from_iter([("source".into(), source)]),
        })
    }

    #[test]
    fn drained_queue_preserves_receipt_order_and_resets_its_budget() -> Result<(), Fault> {
        let mut queue = Queue::default();
        queue.append(message(json!({ "kind": "app", "producer": "telemetry" })), 100, 1)?;
        assert!(!queue.extending());
        for producer in ["managed-team", "managed-team-settlement"] {
            let mut queue = Queue::default();
            queue.append(message(json!({ "kind": "app", "producer": producer })), 200, 1)?;
            assert!(queue.extending());
        }
        queue.append(message(json!({ "kind": "app", "producer": "managed-team" })), 200, 2)?;
        assert!(queue.extending());
        assert_eq!(queue.bytes(), 300);
        let input = concat!(
            r#"{"provider":"offline","model":"fixture","traceId":"trace","#,
            r#""turn":1,"maxParallel":1,"tools":[],"history":[]}"#
        );
        let config = serde_json::from_str(input).map_err(|_| Fault::InvalidConfig)?;
        let mut run = AgentRun::new(config)?;
        run.injected = queue;
        let mut step = Step::default();
        run.project_injected(&mut step);
        run.project_injected(&mut step);
        let producer = step.history.first().and_then(|event| match event {
            crate::run_engine::HistoryEvent::User { message } => message
                .extra
                .get("source")
                .and_then(|source| source.get("producer"))
                .and_then(Value::as_str),
            _ => None,
        });
        assert_eq!(producer, Some("telemetry"));
        assert_eq!(step.history.len(), 2);
        run.injected.clear();
        assert_eq!(run.injected.count(), 0);
        assert_eq!(run.injected.bytes(), 0);
        assert!(!run.injected.extending());
        Ok(())
    }
}
