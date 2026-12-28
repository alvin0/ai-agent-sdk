//! Publish completed compaction effects through the session's existing event queue.
use super::{Checkpoint, CompactionTrigger, JsonSession, Stamp};
use crate::run_engine::{
    Fault,
    event_queue::Delivery,
    observation::record::Ended,
    protocol::Maintenance,
    protocol::maintenance::{Backoff, Status, Trigger},
    session_stream::{Facts, TurnEnd},
    wire::{WireFault, encode},
};
use serde::Serialize;
use serde_json::json;

pub(super) struct Attempt {
    pub(super) id: String,
    pub(super) trigger: CompactionTrigger,
    pub(super) before: f64,
}

impl Attempt {
    fn trigger(&self) -> Trigger {
        match self.trigger {
            CompactionTrigger::Manual => Trigger::Manual,
            CompactionTrigger::Pressure => Trigger::Pressure,
            CompactionTrigger::ContextOverflow => Trigger::ContextOverflow,
        }
    }

    pub(super) fn started(&self) -> Maintenance {
        Maintenance::CompactionStart {
            compaction_id: self.id.clone(),
            trigger: self.trigger(),
            estimated_input_tokens: self.before,
        }
    }

    pub(super) fn failed(&self, error: &str) -> Maintenance {
        Maintenance::CompactionEnd {
            compaction_id: self.id.clone(),
            trigger: self.trigger(),
            status: Status::Failed,
            shadowed_seqs: vec![],
            estimated_tokens_before: self.before,
            estimated_tokens_after: self.before,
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
        use crate::run_engine::CompactionBackoff;
        Maintenance::CompactionEnd {
            compaction_id: self.id.clone(),
            trigger: self.trigger(),
            status: Status::Completed,
            shadowed_seqs: checkpoint
                .shadowed_seqs
                .iter()
                .map(|sequence| u64::from(sequence.value()))
                .collect(),
            estimated_tokens_before: checkpoint.estimated_tokens_before,
            estimated_tokens_after: checkpoint.estimated_tokens_after,
            threshold_tokens: checkpoint.threshold_tokens,
            estimated_non_compactable_tokens: Some(checkpoint.estimated_non_compactable_tokens),
            backoff_reason: checkpoint.backoff_reason.map(|backoff| match backoff {
                CompactionBackoff::LowSavings => Backoff::LowSavings,
                CompactionBackoff::UnreachableThreshold => Backoff::UnreachableThreshold,
            }),
            cooldown_steps: checkpoint.cooldown_steps.map(u64::from),
            summary: Some(checkpoint.summary.clone()),
            error: None,
            usage: checkpoint.usage.clone(),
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
                let trigger = match trigger {
                    Trigger::Manual => "manual",
                    Trigger::Pressure => "pressure",
                    Trigger::ContextOverflow => "context-overflow",
                };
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
        let Some(active) = self.active.as_mut() else {
            return encode(value);
        };
        let Some(stream) = &active.stream else {
            return encode(value);
        };
        let delivery = stream.send(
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
        );
        match delivery {
            Ok(delivery) => attach(value, delivery, false),
            Err(WireFault::Run(Fault::EventBufferOverflow)) => {
                active.maintenance_overflow = true;
                stream.close()?;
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
