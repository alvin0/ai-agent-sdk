use crate::model::Message;
use crate::run_engine::{AgentRun, Fault, HistoryEvent, Phase, Step};
use crate::session::{PendingInput, SessionInputAdmission};
use serde_json::Value;
use std::sync::Arc;

#[derive(Default)]
pub(in crate::run_engine) struct Queue {
    admission: SessionInputAdmission,
    entries: Vec<Arc<Message>>,
    row_bytes: Vec<u64>,
    bytes: u64,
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
        self.admission.pending() == PendingInput::Extending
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
        matches!(
            self.phase,
            Phase::Model(_)
                | Phase::ModelCheckpoint(_)
                | Phase::CaptureCatalog(_)
                | Phase::TerminalGate(_)
                | Phase::Tools(_)
                | Phase::ScheduledTools(_)
        )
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

fn extends_round(message: &Message) -> bool {
    let Some(source) = message.extra.get("source") else {
        return false;
    };
    match source.get("kind").and_then(Value::as_str) {
        Some("user") => true,
        Some("app") => source.get("producer").and_then(Value::as_str) == Some("managed-team"),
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
