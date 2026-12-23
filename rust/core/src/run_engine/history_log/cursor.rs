//! Identify the journal changes since a turn last borrowed a shared history.
use super::HistoryLog;
use crate::model::Message;
use std::sync::Arc;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(in crate::run_engine) struct Cursor {
    entries: usize,
    generation: u32,
}

pub(in crate::run_engine) enum Transcript<'a> {
    Current,
    Appended(Vec<&'a Arc<Message>>),
    Replaced {
        messages: Vec<&'a Arc<Message>>,
        task_changed: bool,
    },
}

impl HistoryLog {
    pub(in crate::run_engine) fn cursor(&self) -> Cursor {
        Cursor {
            entries: self.entries.rows().len(),
            generation: self.generation(),
        }
    }

    pub(in crate::run_engine) fn changes(&self, prior: Cursor) -> (Cursor, Transcript<'_>) {
        let current = self.cursor();
        let transcript = if prior == current {
            Transcript::Current
        } else if prior.generation != current.generation || prior.entries > current.entries {
            Transcript::Replaced {
                messages: self.messages().collect(),
                task_changed: self
                    .index
                    .task_changed_since(u32::try_from(prior.entries).unwrap_or(u32::MAX)),
            }
        } else {
            Transcript::Appended(
                self.entries
                    .rows()
                    .get(prior.entries..)
                    .into_iter()
                    .flatten()
                    .filter_map(|entry| entry.event.message())
                    .collect(),
            )
        };
        (current, transcript)
    }
}

#[cfg(test)]
mod tests {
    use super::{Cursor, HistoryLog, Transcript};
    use crate::model::{ContentBlock, ExtraFields, Message};
    use crate::run_engine::{
        Fault, HistoryEvent,
        history_log::{LimitsInput, Write},
        history_surface::{Operation, Replacement, Sequence},
        wire::WireFault,
    };
    use serde_json::json;

    fn event(id: &str) -> HistoryEvent {
        let message = Message {
            role: "user".into(),
            content: vec![ContentBlock {
                kind: "text".into(),
                fields: ExtraFields::from_iter([("text".into(), json!(id))]),
            }],
            extra: ExtraFields::from_iter([("id".into(), json!(id)), ("source".into(), json!({"kind": "user"}))]),
        };
        HistoryEvent::User {
            message: message.into(),
        }
    }

    #[test]
    fn appending_reads_only_unseen_rows_while_replacing_rebuilds_the_projection() -> Result<(), WireFault> {
        let mut journal = HistoryLog::new(LimitsInput::default()).map_err(WireFault::Run)?;
        let initial = Cursor::default();
        assert!(matches!(journal.changes(initial).1, Transcript::Current));
        journal.append(vec![event("first"), event("second")])?;
        let (prior, transcript) = journal.changes(initial);
        assert!(matches!(transcript, Transcript::Appended(messages) if messages.len() == 2));

        journal.append(vec![event("third")])?;
        assert_eq!(journal.generation(), 0);
        let (prior, transcript) = journal.changes(prior);
        assert!(matches!(transcript, Transcript::Appended(messages) if messages.len() == 1));
        assert!(matches!(journal.changes(prior).1, Transcript::Current));

        let second = Sequence::checked(2).map_err(|_| WireFault::Run(Fault::InvalidHistorySnapshot))?;
        let replace = Replacement::explicit(vec![second]).map_err(|_| WireFault::Run(Fault::InvalidHistorySnapshot))?;
        journal.append_batch(vec![Write {
            event: event("replacement"),
            surface_op: Operation::Replace(replace),
        }])?;
        assert_eq!(journal.generation(), 1);
        let (_, transcript) = journal.changes(prior);
        let Transcript::Replaced {
            messages,
            task_changed: true,
        } = transcript
        else {
            return Err(WireFault::Run(Fault::InvalidHistorySnapshot));
        };
        assert_eq!(messages.len(), 3);
        assert!(
            messages
                .iter()
                .any(|message| message.extra.get("id").and_then(serde_json::Value::as_str) == Some("replacement"))
        );
        assert!(
            !messages
                .iter()
                .any(|message| message.extra.get("id").and_then(serde_json::Value::as_str) == Some("second"))
        );
        Ok(())
    }
}
