//! Poll only the bodies the scheduler has launched. Dropping the group drops every body.
use super::Resources;
use crate::{
    Cancel, Error, PreparedTool,
    core::run_engine::{Completion, Effect, EffectId, SlotId, ToolCall, ToolSettlement},
};
use std::{collections::BTreeMap, future::poll_fn, task::Poll, time::Duration};
use tokio::time::Sleep;

#[derive(Default)]
pub(super) struct Group {
    prepared: BTreeMap<SlotId, PreparedTool>,
    running: BTreeMap<SlotId, Body>,
}

struct Body {
    work: PreparedTool,
    timer: Option<std::pin::Pin<Box<Sleep>>>,
    ready: Option<ToolSettlement>,
}

impl Body {
    fn poll(&mut self, slot: SlotId, cx: &mut std::task::Context<'_>) {
        if self.ready.is_some() {
            return;
        }
        let result = if self.timer.as_mut().is_some_and(|t| t.as_mut().poll(cx).is_ready()) {
            None
        } else if let Poll::Ready(value) = self.work.body.as_mut().poll(cx) {
            Some(value)
        } else {
            return;
        };
        self.ready = Some(ToolSettlement::settled(slot, result));
    }
}

impl Resources {
    fn prepare(&self, call: ToolCall, at: (u32, u32), cancel: Cancel) -> Result<PreparedTool, Error> {
        let tool = self
            .tools
            .get(call.name())
            .ok_or_else(|| Error::host("missing tool handle"))?;
        call.prepare(tool.as_ref(), at, cancel)
    }
}

impl Group {
    pub(super) async fn perform(
        &mut self,
        host: &Resources,
        effect: Effect,
        cancel: Cancel,
    ) -> Result<Completion, Error> {
        match effect {
            Effect::ExecuteTool {
                id, call, step, turn, ..
            } => {
                let result = match host.prepare(call, (turn, step), cancel) {
                    Ok(tool) => tool.body.await,
                    Err(error) => Err(error),
                };
                Ok(Completion::executed(id, result))
            }
            Effect::PrepareTool {
                id,
                slot,
                call,
                step,
                turn,
                ..
            } => {
                let mode = host.prepare(call, (turn, step), cancel).map(|tool| {
                    let mode = tool.mode;
                    self.prepared.insert(slot, tool);
                    mode
                });
                Ok(Completion::prepared(id, slot, mode))
            }
            Effect::StartTool {
                id,
                slot,
                deadline,
                settle,
                ..
            } => {
                self.launch(slot, deadline.map(|time| time.duration()))?;
                match settle {
                    Some(slots) => self.settle(id, slots).await,
                    None => Ok(Completion::ToolStarted { id }),
                }
            }
            Effect::SettleTools { id, slots, .. } => self.settle(id, slots).await,
            _ => Err(Error::host("unsupported session effect")),
        }
    }

    fn launch(&mut self, slot: SlotId, deadline: Option<Duration>) -> Result<(), Error> {
        let work = self
            .prepared
            .remove(&slot)
            .ok_or_else(|| Error::host("unknown tool slot"))?;
        let timer = deadline.map(|delay| Box::pin(tokio::time::sleep(delay)));
        self.running.insert(
            slot,
            Body {
                work,
                timer,
                ready: None,
            },
        );
        Ok(())
    }

    async fn settle(&mut self, id: EffectId, slots: Vec<SlotId>) -> Result<Completion, Error> {
        if slots.iter().any(|slot| !self.running.contains_key(slot)) {
            return Err(Error::host("unknown settlement slot"));
        }
        poll_fn(|cx| {
            for (&slot, body) in &mut self.running {
                body.poll(slot, cx);
            }
            if slots
                .iter()
                .all(|slot| self.running.get(slot).is_some_and(|body| body.ready.is_some()))
            {
                Poll::Ready(())
            } else {
                Poll::Pending
            }
        })
        .await;
        let results = slots
            .into_iter()
            .filter_map(|slot| self.running.remove(&slot)?.ready)
            .collect();
        Ok(Completion::ToolsSettled { id, results })
    }
}
