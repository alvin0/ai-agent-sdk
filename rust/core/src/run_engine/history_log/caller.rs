use super::{HistoryEvent, HistoryLog, Operation, WireFault, Write};
use crate::model::Message;
use crate::run_engine::history_surface::Sequence;

#[derive(Deserialize)]
pub(in crate::run_engine) struct Node {
    pub(in crate::run_engine) seq: Sequence,
    pub(in crate::run_engine) message: Arc<Message>,
}
use crate::run_engine::{Effect, Fault, history_pairing, store_call::call};
use serde::Deserialize;
use std::sync::Arc;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Accepted {
    seq: Option<Sequence>,
    event: HistoryEvent,
    surface_op: Operation,
}

fn entries(owner: u32) -> Result<Vec<Write<HistoryEvent>>, WireFault> {
    let rows: Vec<Box<serde_json::value::RawValue>> = call(owner, "entries", &[(); 0])?;
    rows.into_iter()
        .map(|row| super::restored::stored(&row).map(|stored| stored.write))
        .collect()
}

impl From<Accepted> for Write<HistoryEvent> {
    fn from(row: Accepted) -> Self {
        Self {
            event: row.event,
            surface_op: row.surface_op,
        }
    }
}

fn append(owner: u32, write: Write<HistoryEvent>) -> Result<Accepted, WireFault> {
    match write.surface_op {
        Operation::Append(_) if matches!(&write.event, HistoryEvent::Assistant { .. }) => {
            call(owner, "recordAssistant", &[write.event])
        }
        Operation::Append(_) => call(owner, "append", &[write.event]),
        op => call(owner, "append", &(write.event, op)),
    }
}

fn batch(owner: u32, writes: &[Write<HistoryEvent>]) -> Result<Vec<Accepted>, WireFault> {
    call(owner, "appendBatch", &[writes])
}

impl HistoryLog {
    pub(super) fn offer(
        &mut self,
        writes: Vec<Write<HistoryEvent>>,
        queued: Option<std::ops::Range<usize>>,
        atomic: bool,
    ) -> Result<Vec<Write<HistoryEvent>>, WireFault> {
        let Some(owner) = self.caller else { return Ok(writes) };
        if atomic {
            return self.receive(owner, batch(owner, &writes)?);
        }
        let mut accepted = Vec::with_capacity(writes.len());
        let mut remaining = writes.into_iter();
        if let Some(range) = queued {
            for write in remaining.by_ref().take(range.start) {
                accepted.push(append(owner, write)?);
            }
            let group = remaining.by_ref().take(range.len()).collect::<Vec<_>>();
            accepted.extend(batch(owner, &group)?);
        }
        for write in remaining {
            accepted.push(append(owner, write)?);
        }
        self.receive(owner, accepted)
    }

    fn receive(&mut self, owner: u32, accepted: Vec<Accepted>) -> Result<Vec<Write<HistoryEvent>>, WireFault> {
        // An application hook can append to its store between engine writes.
        if let Some(first) = accepted.first().and_then(|row| row.seq) {
            let start = usize::try_from(first.value()).map_err(|_| WireFault::Run(Fault::IdExhausted))?;
            let missing = start.saturating_sub(self.next_entry());
            if missing > 0 {
                let rows = entries(owner)?;
                let tail = rows.into_iter().skip(self.entries.rows().len()).take(missing);
                self.append_rows(tail.collect(), (false, None), super::transactions::Origin::New)?;
            }
        }
        Ok(accepted.into_iter().map(Write::from).collect())
    }

    pub(in crate::run_engine) fn caller_generation(&self) -> Result<u32, WireFault> {
        match self.caller {
            Some(owner) => call(owner, "generation", &[(); 0]),
            None => Ok(self.generation()),
        }
    }

    pub(in crate::run_engine) fn project_caller(
        &self,
        history: &[Arc<Message>],
        effects: &mut [Effect],
    ) -> Result<(), WireFault> {
        let Some(owner) = self.caller else { return Ok(()) };
        for effect in effects {
            let projected = match effect {
                Effect::BeforeStep { messages, .. } => messages,
                Effect::CheckpointModel { messages, .. } | Effect::Model { messages, .. } => &mut **messages,
                _ => continue,
            };

            self.caller_generation()?;
            let _surface = self.caller_surface()?;
            call::<serde::de::IgnoredAny>(owner, "imageRetentionPolicy", &[(); 0])?;
            let messages: Vec<Arc<Message>> = call(owner, "messages", &[(); 0])?;
            let visible = messages.iter().collect::<Vec<_>>();
            let normalized =
                history_pairing::normalize(&visible).map_err(|_| WireFault::Run(Fault::InvalidModelOutput))?;
            // Preserve prepended memory and hook messages. A hook may replace the transcript entirely.
            let start = projected.len().saturating_sub(history.len());
            if history.is_empty()
                || projected
                    .get(start)
                    .zip(history.first())
                    .is_some_and(|(a, b)| a.extra.get("id") == b.extra.get("id"))
            {
                projected.truncate(start);
                projected.extend(normalized.into_iter().map(std::borrow::Cow::into_owned));
            }
        }
        Ok(())
    }

    pub(in crate::run_engine) fn caller_surface(&self) -> Result<Vec<Node>, WireFault> {
        match self.caller {
            Some(owner) => call(owner, "surface", &[(); 0]),
            None => Ok(self
                .surface()
                .map(|row| Node {
                    seq: row.seq,
                    message: row.message.clone(),
                })
                .collect()),
        }
    }

    pub(in crate::run_engine) fn current_turn(&self, input: Option<&Message>) -> Result<u32, WireFault> {
        let Some(owner) = self.caller else {
            return Ok(self.turn_with(input));
        };
        let entries = entries(owner)?;
        let count = entries
            .iter()
            .filter(|row| {
                matches!(&row.event,
            HistoryEvent::User { message } if super::human_input(message))
            })
            .count();
        let total = count.saturating_add(usize::from(input.is_some_and(super::human_input)));
        u32::try_from(total.max(1)).map_err(|_| WireFault::Run(Fault::IdExhausted))
    }
}
