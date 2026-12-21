//! Match batched host receipts before updating run delivery evidence.
use crate::{
    accounting::policy::{self, TerminalDelivery},
    run_engine::report::{Delivery, DeliveryBoundary, DeliveryMode},
};
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum Status {
    Accepted,
    Rejected,
    Disabled,
}

impl Status {
    fn as_str(self) -> &'static str {
        match self {
            Self::Accepted => "accepted",
            Self::Rejected => "rejected",
            Self::Disabled => "disabled",
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Receipt {
    status: Status,
    durable: bool,
    boundary: DeliveryBoundary,
    #[serde(default, rename = "reason", deserialize_with = "reason")]
    _reason: Option<RejectionReason>,
}

fn reason<'de, D: serde::Deserializer<'de>>(decoder: D) -> Result<Option<RejectionReason>, D::Error> {
    RejectionReason::deserialize(decoder).map(Some)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum RejectionReason {
    Capacity,
    Closed,
    ProcessorFailed,
    ExporterUnavailable,
}

impl Receipt {
    fn decode(receipt: Value) -> Result<Self, Value> {
        // Preserve validation order and error text for malformed user callback results.
        let fields = receipt
            .as_object()
            .ok_or_else(|| type_error("observation receipt must be an object"))?;
        let status = matches!(
            fields.get("status").and_then(Value::as_str),
            Some("accepted" | "rejected" | "disabled"),
        );
        let durable = fields.get("durable").and_then(Value::as_bool);
        let boundary = matches!(
            fields.get("boundary").and_then(Value::as_str),
            Some("none" | "local-durable" | "remote-acknowledged"),
        );
        let reason = fields.get("reason").is_none_or(|reason| {
            matches!(
                reason.as_str(),
                Some("capacity" | "closed" | "processor-failed" | "exporter-unavailable"),
            )
        });
        for (valid, message) in [
            (status, "observation receipt status is invalid"),
            (durable.is_some(), "observation receipt durable flag is invalid"),
            (boundary, "observation receipt boundary is invalid"),
            (reason, "observation receipt reason is invalid"),
        ] {
            if !valid {
                return Err(type_error(message));
            }
        }
        let receipt: Self =
            serde_json::from_value(receipt).map_err(|_| type_error("observation receipt could not be read"))?;
        if receipt.durable != (receipt.boundary != DeliveryBoundary::None) {
            return Err(type_error("observation receipt durable flag contradicts its boundary"));
        }
        if receipt.status != Status::Accepted && receipt.durable {
            return Err(type_error(
                "a rejected or disabled observation receipt cannot claim durability",
            ));
        }
        Ok(receipt)
    }
}

fn type_error(message: &str) -> Value {
    json!({ "type": "TypeError", "message": message })
}

#[derive(Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case", rename_all_fields = "camelCase")]
pub(in crate::run_engine) enum CaptureReply {
    Capture { event_id: String, receipt: Value },
    CaptureFailed { event_id: String, error: Value },
}

impl CaptureReply {
    fn event_id(&self) -> &str {
        match self {
            Self::Capture { event_id, .. } | Self::CaptureFailed { event_id, .. } => event_id,
        }
    }
}

fn capture_receipt(event_id: &str, reply: CaptureReply) -> Result<Receipt, Value> {
    match reply {
        CaptureReply::Capture { receipt, .. } => {
            let received = receipt.get("eventId").and_then(Value::as_str);
            if receipt.is_object() && received != Some(event_id) {
                return Err(type_error("observation receipt eventId mismatch"));
            }
            Receipt::decode(receipt)
        }
        CaptureReply::CaptureFailed { error, .. } => Err(error),
    }
}

pub(super) struct CaptureTicket {
    pub(super) event_id: String,
    pub(super) checkpoint: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(in crate::run_engine) enum Fault {
    AlreadyPending,
    ReceiptCount,
    WrongEvent,
}

pub(super) struct Tracker {
    delivery: Delivery,
    pending: Vec<CaptureTicket>,
    terminal_audit_failure: bool,
}

impl Tracker {
    pub(super) fn new(mode: DeliveryMode) -> Self {
        Self {
            delivery: Delivery::observed(mode),
            pending: Vec::new(),
            terminal_audit_failure: false,
        }
    }

    pub(super) fn reserve(&mut self, tickets: Vec<CaptureTicket>) -> Result<(), Fault> {
        if !self.pending.is_empty() {
            return Err(Fault::AlreadyPending);
        }
        self.pending = tickets;
        Ok(())
    }

    pub(super) fn validate(&self, replies: &[CaptureReply]) -> Result<(), Fault> {
        if replies.len() != self.pending.len() {
            return Err(Fault::ReceiptCount);
        }
        if self
            .pending
            .iter()
            .zip(replies)
            .any(|(pending, reply)| pending.event_id != reply.event_id())
        {
            return Err(Fault::WrongEvent);
        }
        Ok(())
    }

    pub(super) fn receive(&mut self, replies: Vec<CaptureReply>) {
        for (pending, reply) in std::mem::take(&mut self.pending).into_iter().zip(replies) {
            let receipt = capture_receipt(&pending.event_id, reply);
            self.apply(receipt, pending.checkpoint);
        }
    }

    fn apply(&mut self, receipt: Result<Receipt, Value>, checkpoint: bool) {
        let (accepted, durable) = match receipt {
            Ok(receipt) => {
                let accepted = receipt.status == Status::Accepted;
                self.delivery.capture(accepted, receipt.boundary);
                if checkpoint && (!accepted || !receipt.durable) {
                    self.delivery.failure(json!({
                        "type": "AgentSdkError",
                        "message": format!("run terminal checkpoint was {}", receipt.status.as_str()),
                        "code": "OBSERVABILITY_CAPTURE_REJECTED",
                    }));
                }
                (accepted, receipt.durable)
            }
            Err(error) => {
                self.delivery.capture(false, DeliveryBoundary::None);
                self.delivery.failure(error);
                (false, false)
            }
        };
        if checkpoint {
            self.terminal_audit_failure =
                policy::terminal_delivery(accepted, durable, self.delivery.mode() == DeliveryMode::Audit)
                    == TerminalDelivery::AuditFailed;
        }
    }

    pub(super) fn failure(&mut self, error: Value) {
        self.delivery.failure(error);
    }

    pub(super) fn merge_model(&mut self, evidence: &Delivery) {
        self.delivery.absorb(evidence);
    }

    pub(super) fn summary(&self) -> Delivery {
        self.delivery
            .with_pending(self.pending.iter().filter(|pending| pending.checkpoint).count())
    }

    pub(super) fn mode(&self) -> DeliveryMode {
        self.delivery.mode()
    }

    pub(super) fn audit_failed(&self) -> bool {
        self.terminal_audit_failure
    }
}

#[cfg(test)]
mod tests {
    use super::{CaptureReply, CaptureTicket, DeliveryMode, Fault, Tracker};

    fn receive(tracker: &mut Tracker, replies: Vec<CaptureReply>) -> Result<(), Fault> {
        tracker.validate(&replies)?;
        tracker.receive(replies);
        Ok(())
    }
    use serde_json::json;

    fn capture(event_id: &str, boundary: &str, durable: bool) -> CaptureReply {
        CaptureReply::Capture {
            event_id: event_id.into(),
            receipt: json!({
                "eventId": event_id, "status": "accepted", "durable": durable, "boundary": boundary,
            }),
        }
    }

    #[test]
    fn carrier_mismatch_preserves_the_pending_batch() -> Result<(), Box<dyn std::error::Error>> {
        let mut tracker = Tracker::new(DeliveryMode::Audit);
        tracker
            .reserve(vec![CaptureTicket {
                event_id: "event".into(),
                checkpoint: true,
            }])
            .map_err(|_| "cannot reserve capture")?;
        assert_eq!(
            receive(&mut tracker, vec![capture("late", "none", false)]),
            Err(Fault::WrongEvent)
        );
        assert_eq!(
            serde_json::to_value(tracker.summary())?.get("pendingCritical"),
            Some(&json!(1))
        );
        assert_eq!(
            receive(&mut tracker, vec![capture("event", "local-durable", true)]),
            Ok(())
        );
        assert!(
            serde_json::to_value(tracker.summary())?
                .get("complete")
                .and_then(serde_json::Value::as_bool)
                .unwrap_or_default()
        );
        assert!(!tracker.audit_failed());
        Ok(())
    }

    #[test]
    fn invalid_callback_receipt_does_not_discard_other_captures() -> Result<(), Box<dyn std::error::Error>> {
        let mut tracker = Tracker::new(DeliveryMode::Audit);
        tracker
            .reserve(vec![
                CaptureTicket {
                    event_id: "start".into(),
                    checkpoint: false,
                },
                CaptureTicket {
                    event_id: "end".into(),
                    checkpoint: true,
                },
            ])
            .map_err(|_| "cannot reserve captures")?;
        assert_eq!(
            receive(
                &mut tracker,
                vec![capture("start", "local-durable", true), capture("end", "none", true),]
            ),
            Ok(())
        );
        let report = serde_json::to_value(tracker.summary())?;
        assert_eq!(report.get("acceptedCritical"), Some(&json!(1)));
        assert_eq!(report.get("rejectedCritical"), Some(&json!(1)));
        assert_eq!(report.get("pendingCritical"), Some(&json!(0)));
        assert_eq!(report.pointer("/lastFailure/type"), Some(&json!("TypeError")));
        assert!(tracker.audit_failed());
        Ok(())
    }
}
