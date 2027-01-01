use super::{HistoryLog, Pending, Snapshot};
use crate::model::Message;
use crate::run_engine::{Fault, HistoryEvent, injected::Queue, wire::WireFault};
use serde::Serialize;
use std::sync::Arc;

#[derive(Serialize)]
pub(in crate::run_engine) struct WithQueue<'a> {
    version: u8,
    entries: CheckpointRows<'a>,
}

// The checkpoint includes admitted follow-up rows, while the live journal
// remains unchanged until the next wake. Use the committed sequence base.
struct CheckpointRows<'a> {
    committed: Snapshot<'a>,
    messages: &'a [Arc<Message>],
}

impl Serialize for CheckpointRows<'_> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        #[derive(Serialize)]
        #[serde(tag = "kind", rename_all = "camelCase")]
        enum Input<'a> {
            User { message: &'a Message },
        }
        #[derive(Serialize)]
        #[serde(rename_all = "camelCase")]
        struct QueuedRow<'a> {
            seq: usize,
            event: Input<'a>,
            surface_op: &'static str,
        }
        use serde::ser::{Error, SerializeSeq};
        let base = self.committed.entries.len();
        let mut rows = serializer.serialize_seq(base.checked_add(self.messages.len()))?;
        for row in self.committed.entries {
            rows.serialize_element(row)?;
        }
        for (index, message) in self.messages.iter().enumerate() {
            let seq = base
                .checked_add(index)
                .and_then(|n| n.checked_add(1))
                .ok_or_else(|| S::Error::custom("queued history sequence overflow"))?;
            rows.serialize_element(&QueuedRow {
                seq,
                event: Input::User { message },
                surface_op: "append",
            })?;
        }
        rows.end()
    }
}

pub(in crate::run_engine) struct HeldInput {
    message: Arc<Message>,
    row_bytes: u64,
    reserved: u64,
}

impl HeldInput {
    pub(in crate::run_engine) const fn reserved(&self) -> u64 {
        self.reserved
    }
}

impl HistoryLog {
    pub(in crate::run_engine) fn hold_input(
        &self,
        queue: &Queue,
        (held, reserved): (usize, u64),
        message: Arc<Message>,
    ) -> Result<HeldInput, WireFault> {
        let count = self
            .entries
            .rows()
            .len()
            .checked_add(queue.count())
            .and_then(|visible| visible.checked_add(held))
            .and_then(|visible| visible.checked_add(1))
            .and_then(|next| u32::try_from(next).ok())
            .ok_or(WireFault::Run(Fault::IdExhausted))?;
        if u64::from(count) > self.limits.entries {
            return Err(WireFault::Run(Fault::HistoryEntries {
                limit: self.limits.entries,
            }));
        }
        let event = HistoryEvent::User { message };
        self.identifiers
            .scan([&event])
            .map_err(|message| WireFault::Run(Fault::InvalidHistoryContent { message }))?;
        let pending = self.prepare(event, u64::from(count))?;
        let total = self
            .bytes
            .saturating_add(queue.bytes())
            .saturating_add(reserved)
            .saturating_add(pending.bytes);
        if total > self.limits.bytes {
            return Err(WireFault::Run(Fault::HistoryBytes {
                limit: self.limits.bytes,
            }));
        }
        let HistoryEvent::User { message } = pending.event else {
            return Err(WireFault::Run(Fault::InvalidInputMessage));
        };
        let row_bytes = pending
            .bytes
            .checked_sub(digits(count))
            .ok_or(WireFault::Run(Fault::InvalidInputMessage))?;
        Ok(HeldInput {
            message,
            row_bytes,
            reserved: pending.bytes,
        })
    }

    pub(in crate::run_engine) fn commit_held(&mut self, input: HeldInput) -> Result<(u32, Arc<Message>), WireFault> {
        let seq = self.pending_sequence(0)?.value();
        let bytes = input.row_bytes.saturating_add(digits(seq));
        if bytes > self.limits.entry_bytes {
            return Err(WireFault::Run(Fault::HistoryEntryBytes {
                limit: self.limits.entry_bytes,
            }));
        }
        let pending = Pending {
            event: HistoryEvent::User {
                message: input.message.clone(),
            },
            bytes,
        };
        let count = self.commit(vec![pending]).map_err(WireFault::Run)?;
        Ok((count, input.message))
    }

    pub(in crate::run_engine) fn queue(&self, queue: &mut Queue, message: Arc<Message>) -> Result<u32, WireFault> {
        let total = self
            .entries
            .rows()
            .len()
            .checked_add(queue.count())
            .and_then(|count| count.checked_add(1))
            .and_then(|count| u32::try_from(count).ok())
            .ok_or(WireFault::Run(Fault::IdExhausted))?;
        if u64::from(total) > self.limits.entries {
            return Err(WireFault::Run(Fault::HistoryEntries {
                limit: self.limits.entries,
            }));
        }
        let event = HistoryEvent::User { message };
        self.identifiers
            .scan([&event])
            .map_err(|message| WireFault::Run(Fault::InvalidHistoryContent { message }))?;
        if self.drops_images() {
            self.queue_images(queue, event)?;
            return Ok(total);
        }
        let candidate = self.prepare(event, u64::from(total))?;
        let next_size = self.bytes.saturating_add(queue.bytes()).saturating_add(candidate.bytes);
        if next_size > self.limits.bytes {
            return Err(WireFault::Run(Fault::HistoryBytes {
                limit: self.limits.bytes,
            }));
        }
        let HistoryEvent::User { message } = candidate.event else {
            return Err(WireFault::Run(Fault::InvalidInputMessage));
        };
        queue
            .append(message, candidate.bytes, u64::from(total))
            .map_err(WireFault::Run)?;
        Ok(total)
    }

    fn queue_images(&self, queue: &mut Queue, event: HistoryEvent) -> Result<(), WireFault> {
        let earlier = queue.entries().iter().map(|message| HistoryEvent::User {
            message: message.clone(),
        });
        self.trial(earlier.chain([event.clone()]))?;
        // Pending rows are kept intact until the round yields. Charge their
        // own sequence numbers against the unpruned buffer, like snapshot restore.
        let limits = self.limits.before_pruning();
        let seq = u64::try_from(queue.count()).map_err(|_| WireFault::Run(Fault::IdExhausted))? + 1;
        let bytes = Self::measure(&event, seq, (&super::Operation::default(), &None), limits.entry_bytes)?;
        if queue.bytes().saturating_add(bytes) > limits.bytes {
            return Err(WireFault::Run(Fault::HistoryBytes { limit: limits.bytes }));
        }
        let HistoryEvent::User { message } = event else {
            return Err(WireFault::Run(Fault::InvalidInputMessage));
        };
        queue.append(message, bytes, seq).map_err(WireFault::Run)
    }

    pub(in crate::run_engine) fn checkpoint<'a>(&'a self, queue: &'a Queue) -> WithQueue<'a> {
        let committed = self.snapshot();
        WithQueue {
            version: committed.version,
            entries: CheckpointRows {
                committed,
                messages: queue.entries(),
            },
        }
    }

    pub(in crate::run_engine) fn append_queued(&mut self, queue: &mut Queue) -> Result<u32, WireFault> {
        let start = u64::try_from(self.entries.rows().len()).map_err(|_| WireFault::Run(Fault::IdExhausted))?;
        let staged = queue
            .entries()
            .iter()
            .zip(queue.row_sizes(start + 1))
            .map(|(message, bytes)| {
                if !self.drops_images() && bytes > self.limits.entry_bytes {
                    return Err(WireFault::Run(Fault::HistoryEntryBytes {
                        limit: self.limits.entry_bytes,
                    }));
                }
                Ok(Pending {
                    event: HistoryEvent::User {
                        message: message.clone(),
                    },
                    bytes,
                })
            })
            .collect::<Result<Vec<_>, _>>()?;
        let count = if self.caller.is_some() {
            let writes = staged
                .into_iter()
                .map(|row| super::Write {
                    event: row.event,
                    surface_op: super::Operation::default(),
                })
                .collect();
            let writes = self.offer(writes, None, true)?;
            self.append_rows(writes, (false, None), super::transactions::Origin::New)?;
            u32::try_from(self.entries.rows().len()).map_err(|_| WireFault::Run(Fault::IdExhausted))?
        } else {
            self.commit(staged).map_err(WireFault::Run)?
        };
        queue.clear();
        Ok(count)
    }
}

fn digits(seq: u32) -> u64 {
    seq.checked_ilog10().map_or(1, |value| u64::from(value) + 1)
}

#[cfg(test)]
mod tests {
    use super::{Fault, HistoryEvent, HistoryLog, Queue, WireFault};
    use crate::model::{ContentBlock, ExtraFields, Message};
    use crate::run_engine::history_log::LimitsInput;
    use serde_json::json;

    fn input(id: &str, body: String) -> std::sync::Arc<Message> {
        std::sync::Arc::new(Message {
            role: "user".into(),
            content: vec![ContentBlock {
                kind: "text".into(),
                fields: ExtraFields::from_iter([("text".into(), json!(body))]),
            }],
            extra: ExtraFields::from_iter([("id".into(), json!(id)), ("source".into(), json!({ "kind": "user" }))]),
        })
    }

    #[test]
    fn inherited_widths_obey_destination_limits_without_reencoding() -> Result<(), WireFault> {
        let mut source = HistoryLog::new(LimitsInput::default()).map_err(WireFault::Run)?;
        for i in 1..=12 {
            source.append(vec![HistoryEvent::User {
                message: input(&i.to_string(), "\\\"🧪1234".repeat(i)),
            }])?;
            let mut log = HistoryLog::new(LimitsInput {
                max_entry_bytes: Some(source.bytes),
                max_bytes: Some(source.bytes),
                ..LimitsInput::default()
            })
            .map_err(WireFault::Run)?;
            log.inherit_completed(&source)?;
            assert_eq!(log.bytes, source.bytes);
            assert_eq!(
                log.entries
                    .rows()
                    .iter()
                    .filter_map(|row| row.validated_bytes.map(std::num::NonZeroU64::get))
                    .sum::<u64>(),
                log.bytes
            );
            let mut short = HistoryLog::new(LimitsInput {
                max_entry_bytes: Some(source.bytes - 1),
                max_bytes: Some(source.bytes - 1),
                ..LimitsInput::default()
            })
            .map_err(WireFault::Run)?;
            let result = short.inherit_completed(&source);
            if i == 1 {
                assert!(matches!(result, Err(WireFault::Run(Fault::HistoryEntryBytes { .. }))));
            } else {
                assert!(matches!(result, Err(WireFault::Run(Fault::HistoryBytes { .. }))));
            }
            assert!(short.entries.rows().is_empty());
        }
        Ok(())
    }

    #[test]
    fn pending_capacity_does_not_lose_prior_items_when_delivery_is_rejected() -> Result<(), WireFault> {
        for bound in [256, 512, 1024] {
            let mut log = HistoryLog::new(LimitsInput {
                max_entries: Some(2),
                max_entry_bytes: Some(bound),
                max_bytes: Some(bound * 3),
            })
            .map_err(WireFault::Run)?;
            let mut queue = Queue::default();
            assert_eq!(log.queue(&mut queue, input("one", "One".into()))?, 1);
            assert!(matches!(
                log.queue(&mut queue, input("oversized", "é".repeat(2048))),
                Err(WireFault::Run(Fault::HistoryEntryBytes { .. }))
            ));
            assert_eq!(log.queue(&mut queue, input("two", "Two".into()))?, 2);
            assert!(matches!(
                log.queue(&mut queue, input("three", "Three".into())),
                Err(WireFault::Run(Fault::HistoryEntries { limit: 2 }))
            ));

            log.append(vec![HistoryEvent::User {
                message: input("interrupting", "First".into()),
            }])?;
            assert!(matches!(
                log.append_queued(&mut queue),
                Err(WireFault::Run(Fault::HistoryEntries { limit: 2 }))
            ));
            assert_eq!(queue.count(), 2);
            assert_eq!(log.entries.rows().len(), 1);
        }
        Ok(())
    }
    #[test]
    fn moving_queued_rows_recharges_only_sequence_digits() -> Result<(), WireFault> {
        for count in [9, 99, 999] {
            let mut log = HistoryLog::new(LimitsInput::default()).map_err(WireFault::Run)?;
            let mut queue = Queue::default();
            let queued = input("queued", "Inspect 💡.".into());
            log.queue(&mut queue, queued.clone())?;
            let reserved = queue.bytes();
            log.append(
                (0..count)
                    .map(|index| HistoryEvent::User {
                        message: input(&format!("before-{index}"), "Work.".into()),
                    })
                    .collect(),
            )?;
            let original = log.bytes;
            let direct = log.prepare(HistoryEvent::User { message: queued }, count + 1)?.bytes;
            let checkpoint = serde_json::to_string(&log.checkpoint(&queue)).map_err(WireFault::Output)?;
            assert_eq!(queue.count(), 1);
            log.append_queued(&mut queue)?;
            assert_eq!(
                checkpoint,
                serde_json::to_string(&log.snapshot()).map_err(WireFault::Output)?
            );
            assert_eq!(log.bytes - original, direct);
            assert_eq!(direct, reserved + u64::from((count + 1).ilog10()));
            assert_eq!(queue.count(), 0);
        }
        Ok(())
    }
}
