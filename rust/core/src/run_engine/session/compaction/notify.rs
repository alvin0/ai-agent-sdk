//! Publish completed compaction effects through the session's existing event queue.
use super::{Checkpoint, CompactionTrigger, JsonSession, Stamp};
use crate::run_engine::{
    Fault,
    event_queue::Delivery,
    observation::record::Ended,
    protocol::Maintenance,
    protocol::maintenance::Status,
    session_stream::{Facts, TurnEnd},
    wire::{WireFault, encode},
};
use serde::Serialize;
use serde_json::json;

#[derive(Clone)]
pub(super) struct Attempt {
    pub(super) id: String,
    pub(super) trigger: CompactionTrigger,
    pub(super) before: f64,
}

impl Attempt {
    pub(super) fn started(&self) -> Maintenance {
        self.start_with(self.before)
    }

    pub(super) fn start_with<T, U>(&self, before: T) -> Maintenance<T, U> {
        Maintenance::CompactionStart {
            compaction_id: self.id.clone(),
            trigger: self.trigger,
            estimated_input_tokens: before,
        }
    }

    pub(super) fn failed(&self, error: &str) -> Maintenance {
        self.failure_with(error, self.before)
    }

    pub(super) fn failure_with<T: Copy, U>(&self, error: &str, before: T) -> Maintenance<T, U> {
        Maintenance::CompactionEnd {
            compaction_id: self.id.clone(),
            trigger: self.trigger,
            status: Status::Failed,
            shadowed_seqs: vec![],
            estimated_tokens_before: before,
            estimated_tokens_after: before,
            threshold_tokens: None,
            estimated_non_compactable_tokens: None,
            backoff_reason: None,
            cooldown_steps: None,
            summary: None,
            error: Some(error.into()),
            usage: None,
        }
    }

    pub(super) fn completed(&self, checkpoint: &Checkpoint) -> Maintenance {
        self.completed_with(checkpoint, std::convert::identity, Clone::clone)
    }

    pub(super) fn completed_with<T, U>(
        &self,
        checkpoint: &Checkpoint,
        count: fn(f64) -> T,
        bill: fn(&crate::model::UsageCounters) -> U,
    ) -> Maintenance<T, U> {
        Maintenance::CompactionEnd {
            compaction_id: self.id.clone(),
            trigger: self.trigger,
            status: Status::Completed,
            shadowed_seqs: checkpoint
                .shadowed_seqs
                .iter()
                .map(|sequence| u64::from(sequence.value()))
                .collect(),
            estimated_tokens_before: count(checkpoint.estimated_tokens_before),
            estimated_tokens_after: count(checkpoint.estimated_tokens_after),
            threshold_tokens: checkpoint.threshold_tokens.map(count),
            estimated_non_compactable_tokens: Some(count(checkpoint.estimated_non_compactable_tokens)),
            backoff_reason: checkpoint.backoff_reason,
            cooldown_steps: checkpoint.cooldown_steps.map(u64::from),
            summary: Some(checkpoint.summary.clone()),
            error: None,
            usage: checkpoint.usage.as_deref().map(bill).map(Box::new),
        }
    }
}

impl JsonSession {
    pub(super) fn publish_maintenance<T: Serialize>(
        &mut self,
        value: &T,
        event: Maintenance,
        stamp: &Stamp,
    ) -> Result<String, WireFault> {
        let packet = self.queue_maintenance_event(value, &event, &stamp.at)?;
        let Some((observer, told)) = self.active.as_mut().and_then(|active| {
            if active.maintenance_overflow && matches!(event, Maintenance::CompactionStart { .. }) {
                None
            } else {
                active.observation.as_mut().zip(Some(&mut active.run.told))
            }
        }) else {
            return match &event {
                Maintenance::CompactionStart { compaction_id, .. } if self.active.is_none() => {
                    self.lend_summary_scope((compaction_id, stamp), packet)
                }
                _ => Ok(packet),
            };
        };
        match &event {
            Maintenance::CompactionStart {
                compaction_id, trigger, ..
            } => {
                let trigger = trigger.kind();
                let opening = (compaction_id.as_str(), told.take_notes(), format!("compact {trigger}"));
                observer.open_compaction(stamp, opening, packet)
            }
            Maintenance::CompactionEnd {
                compaction_id,
                status,
                error,
                ..
            } => {
                let status = match status {
                    Status::Completed => crate::run_engine::report::Status::Success,
                    Status::Failed => crate::run_engine::report::Status::Error,
                };
                let error = error.as_ref();
                let error = error.map(|message| json!({ "type": "CompactionError", "message": message }));
                observer.close_compaction(stamp, (compaction_id, Ended { status, error }), packet)
            }
        }
    }

    fn queue_maintenance_event<T: Serialize>(
        &mut self,
        value: &T,
        event: &Maintenance,
        at: &str,
    ) -> Result<String, WireFault> {
        match self.maintenance_delivery(event, at) {
            Ok(delivery) => attach(value, delivery, false),
            Err(WireFault::Run(Fault::EventBufferOverflow)) => {
                if let Some(active) = self.active.as_mut()
                    && let Some(stream) = &active.stream
                {
                    active.maintenance_overflow = true;
                    stream.close()?;
                }
                attach(
                    value,
                    Delivery {
                        ready: true,
                        ..Delivery::default()
                    },
                    true,
                )
            }
            Err(error) => Err(error),
        }
    }

    pub(super) fn maintenance_delivery(&self, event: &Maintenance, at: &str) -> Result<Delivery, WireFault> {
        let Some(active) = self.active.as_ref() else {
            return Ok(Delivery::default());
        };
        let Some(stream) = &active.stream else {
            return Ok(Delivery::default());
        };
        stream.send(
            (std::slice::from_ref(event), &[]),
            (active.run.opened.events, TurnEnd::Open),
            &Facts {
                at,
                outside: (0, 0),
                effects: &[],
                model: None,
                assistant: None,
                marker_reply: false,
                host_failure: None,
                oversized: None,
            },
        )
    }
}

fn attach(value: &impl Serialize, delivery: Delivery, overflow: bool) -> Result<String, WireFault> {
    if !delivery.ready && !overflow {
        return encode(value);
    }
    let mut packet = serde_json::to_string(value).map_err(WireFault::Output)?;
    packet.pop();
    packet.push_str(r#","eventsReady":true"#);
    if overflow {
        packet.push_str(r#","overflow":true"#);
    }
    if let Some(batch) = &delivery.batch {
        packet.push_str(r#","events":"#);
        packet.push_str(batch.as_json());
    }
    packet.push('}');
    Ok(crate::js_json_utf16::decode_with(packet, true))
}
