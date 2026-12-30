//! Archive original history. A changed or hidden input permanently invalidates its summary.
use super::{ArchiveRequest, ContextMilestone, Error, Message, Messages, Preparation, ProjectionInput, cost, id};
use crate::memory::{
    milestones::{Offer, Projector, Replay, drain, splice},
    optimizer_policy::{Range, balanced},
};
use serde_json::Value;
use std::{
    collections::{HashMap, HashSet},
    future::Future,
    sync::Arc,
};

type Originals<'a> = HashMap<&'a str, &'a Arc<Message>>;

type Inputs = HashMap<String, Arc<Message>>;

pub(super) struct Group {
    inputs: Inputs,
    summary: Arc<Message>,
}

fn same(a: &Arc<Message>, b: &Arc<Message>) -> bool {
    if Arc::ptr_eq(a, b) {
        return true;
    }
    a.role == b.role
        && a.extra.get("source") == b.extra.get("source")
        && a.content.len() == b.content.len()
        && a.content
            .iter()
            .zip(&b.content)
            .all(|(x, y)| x.kind == y.kind && x.fields == y.fields)
}

impl Group {
    fn visible(&self, source: &Originals<'_>, messages: &[Arc<Message>]) -> Result<bool, Error> {
        let present: HashSet<_> = messages.iter().map(|m| id(m)).collect();
        let mut replay = Replay::default();
        for (key, input) in &self.inputs {
            if !replay.visit(present.contains(key.as_str()), || {
                Ok::<_, Error>(source.get(key.as_str()).is_some_and(|m| same(input, m)))
            })? {
                break;
            }
        }
        Ok(replay.valid())
    }

    fn apply(&self, messages: &mut Messages) -> Result<(), Error> {
        let selected = |m: &Arc<Message>| self.inputs.contains_key(id(m));
        splice(
            messages,
            |rows| Ok(rows.iter().position(selected)),
            |rows| {
                rows.retain(|m| !selected(m));
                Ok(())
            },
            |rows, at| {
                rows.insert(at, self.summary.clone());
                Ok(())
            },
        )
    }
}

struct Projection<'a, F> {
    work: &'a Preparation<'a>,
    journal: &'a ProjectionInput,
    source: Originals<'a>,
    messages: Messages,
    pending: Vec<ContextMilestone>,
    current: usize,
    selected: Messages,
    summary: Option<Arc<Message>>,
    archive: Option<F>,
}

pub(super) async fn run<F, Fut>(
    work: &Preparation<'_>,
    journal: &ProjectionInput,
    (source, messages): (&[Arc<Message>], Messages),
    archive: Option<F>,
) -> Result<Messages, Error>
where
    F: Fn(ArchiveRequest) -> Fut,
    Fut: Future<Output = Result<(), Error>>,
{
    let pending = std::mem::take(&mut work.controller.state().pending);
    if pending.is_empty() && work.controller.state().completed.is_empty() {
        return Ok(messages);
    }
    let count = pending.len();
    let mut projection = Projection {
        work,
        journal,
        source: source.iter().map(|m| (id(m), m)).collect(),
        messages,
        pending,
        current: 0,
        selected: Vec::new(),
        summary: None,
        archive,
    };
    drain(&mut projection, count).await?;
    Ok(projection.messages)
}

impl<F> Projection<'_, F> {
    fn item(&self) -> Result<&ContextMilestone, Error> {
        self.pending
            .get(self.current)
            .ok_or_else(|| Error::host("missing milestone"))
    }

    fn targets(&self) -> Result<Option<Vec<&str>>, Error> {
        let state = self.work.controller.state();
        let range = Range {
            through: u64::from(self.item()?.through_seq),
            completed: u64::from(state.through),
            last: self.journal.through,
        };
        let surface = self.journal.surface.iter().map(|(seq, message)| {
            let source = message.extra.get("source")?.get("kind")?.as_str();
            Some((*seq, id(message), source == Some("app")))
        });
        let visible = self.messages.iter().map(|m| id(m)).collect();
        let covered = state
            .completed
            .iter()
            .flat_map(|g| g.inputs.keys().map(String::as_str))
            .collect();
        Ok(range.pick(surface, &visible, &covered))
    }
}

impl<F, Fut> Projector for Projection<'_, F>
where
    F: Fn(ArchiveRequest) -> Fut,
    Fut: Future<Output = Result<(), Error>>,
{
    type Error = Error;
    type Targets = Inputs;

    async fn select(&mut self, slot: usize) -> Result<Option<Inputs>, Error> {
        self.current = slot;
        let Some(ids) = self.targets()? else {
            return Ok(None);
        };
        let current = self.messages.iter().map(|m| (id(m), m)).collect::<HashMap<_, _>>();

        let mut selected = Vec::new();
        let mut inputs = Inputs::new();
        for key in ids {
            if let Some(msg) = current.get(key) {
                selected.push(Arc::clone(msg));
            }
            if let Some(msg) = self.source.get(key) {
                inputs.insert(key.into(), Arc::clone(msg));
            }
        }
        self.selected = selected;
        Ok(Some(inputs))
    }

    async fn balanced(&self, _: &Inputs) -> Result<bool, Error> {
        let ids = |kind: &str, key: &str| -> HashSet<&str> {
            self.selected
                .iter()
                .flat_map(|m| &m.content)
                .filter(|b| b.kind == kind)
                .filter_map(|b| b.fields.get(key).and_then(Value::as_str))
                .collect()
        };
        Ok(balanced(ids("tool-call", "id"), ids("tool-result", "toolCallId")))
    }

    async fn offer(&self) -> Result<Offer, Error> {
        let item = self.item()?;
        Ok(Offer {
            text: Offer::summary(&item.id, &item.summary),
            cost: item.compaction_cost,
            rate: item.history_token_cost.unwrap_or(1.0),
            turns: f64::from(item.remaining_turns),
        })
    }

    async fn stage(&mut self, text: String) -> Result<f64, Error> {
        let owner = self.journal.owner.as_deref().unwrap_or_default();
        let key = crate::run_engine::message_id::message_id(owner, &self.item()?.id);
        let summary = Arc::new(Message::user_text(key, text));
        let saved = cost(&self.selected)?.saturating_sub(cost(std::slice::from_ref(&summary))?);
        self.summary = Some(summary);
        Ok(serde_json::Number::from(saved).as_f64().unwrap_or_default())
    }

    async fn enabled(&self) -> Result<bool, Error> {
        Ok(self.archive.is_some())
    }

    async fn archive(&self) -> bool {
        let (Some(callback), Ok(milestone), Some(snapshot)) =
            (&self.archive, self.item(), self.journal.snapshot.clone())
        else {
            return false;
        };
        callback(ArchiveRequest {
            snapshot,
            milestone: milestone.clone(),
            cancel: self.work.cancel.clone(),
        })
        .await
        .is_ok()
    }

    async fn disposed(&self) -> Result<bool, Error> {
        Ok(self.work.controller.disposed.reason().is_some())
    }

    async fn check(&self) -> Result<(), Error> {
        if let Some(reason) = self.work.caller.reason() {
            return Err(Error::Cancelled {
                reason: reason.to_owned(),
            });
        }
        Ok(())
    }

    async fn skip(&self) -> Result<(), Error> {
        self.work.controller.state().metrics.skipped_milestones += 1;
        Ok(())
    }

    async fn publish(&mut self, inputs: Inputs) -> Result<(), Error> {
        let summary = self.summary.take().ok_or_else(|| Error::host("missing summary"))?;
        let mut state = self.work.controller.state();
        if self.work.controller.disposed.reason().is_some() {
            return Ok(());
        }
        state.completed.push(Group { inputs, summary });
        state.through = self.item()?.through_seq;
        state.metrics.compacted_milestones += 1;
        Ok(())
    }

    async fn count(&self) -> Result<usize, Error> {
        Ok(self.work.controller.state().completed.len())
    }

    async fn matches(&self, slot: usize) -> Result<bool, Error> {
        let state = self.work.controller.state();
        state
            .completed
            .get(slot)
            .map_or(Ok(false), |g| g.visible(&self.source, &self.messages))
    }

    async fn replace(&mut self, slot: usize) -> Result<(), Error> {
        if let Some(group) = self.work.controller.state().completed.get(slot) {
            group.apply(&mut self.messages)?;
        }
        Ok(())
    }

    async fn invalidate(&self, slot: usize) -> Result<(), Error> {
        let mut state = self.work.controller.state();
        if slot < state.completed.len() {
            state.completed.remove(slot);
        }
        Ok(())
    }
}
