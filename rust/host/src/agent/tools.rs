//! Poll only the bodies the scheduler has launched. Dropping the group drops every body.
mod bodies;
mod timing;
use super::program::Alarm;
use super::{Resources, work::Pending};
use crate::core::run_engine::execution::{PolicyId, ToolDeadline};
use crate::{
    Cancel, Error, PreparedTool,
    core::run_engine::{Completion, Effect, EffectId, SlotId, ToolCall, ToolSettlement},
};
use bodies::Running;
use std::{collections::BTreeMap, future::poll_fn, task::Poll};

#[derive(Default)]
pub(super) struct Group {
    pub(super) overrides: Option<std::sync::Arc<super::Tools>>,
    pub(super) programs: Option<Box<super::program::Launches>>,
    pub(super) parent: Option<String>,
    pub(super) requests: super::callbacks::Requests,
    timers: BTreeMap<SlotId, timing::Timer>,
    prepared: BTreeMap<SlotId, PreparedCall>,
    running: BTreeMap<SlotId, Body>,
}

struct Body {
    work: Option<Running>,
    metadata: Option<(crate::ToolCompletion, Option<ToolDeadline>)>,
    pipeline: Option<Alarm>,
    timer: Option<Alarm>,
    ready: Option<ToolSettlement>,
    started: Option<tokio::time::Instant>,
    elapsed: Option<std::time::Duration>,
}

fn sleep(delay: std::time::Duration) -> Alarm {
    Box::pin(tokio::time::sleep(delay))
}

impl Body {
    fn poll(&mut self, slot: SlotId, cx: &mut std::task::Context<'_>) {
        let Some(work) = self.work.as_mut() else {
            return;
        };
        let mut result = if self.pipeline.as_mut().is_some_and(|t| t.as_mut().poll(cx).is_ready()) {
            ToolSettlement::pipeline_timeout(slot)
        } else if self.timer.as_mut().is_some_and(|t| t.as_mut().poll(cx).is_ready()) {
            ToolSettlement::settled(slot, None)
        } else if let Poll::Ready(value) = work.poll(slot, cx) {
            value
        } else {
            return;
        };
        // The scheduler may wait for other slots before collecting this result.
        self.elapsed = self.started.take().map(|time| time.elapsed());
        self.work = None;
        self.timer = None;
        if let Some((meta, deadline)) = self.metadata.take() {
            meta.settled(&mut result, deadline);
        }
        self.ready = Some(result);
    }
}

impl super::SessionBuilder {
    /// Install a structured log sink for tool calls and nested programs. Disabled by default.
    pub fn tool_logger(
        mut self,
        log: impl Fn(crate::observability::LogLevel, &str, &serde_json::Map<String, serde_json::Value>)
        + Send
        + Sync
        + 'static,
    ) -> Self {
        self.handlers.logger = Some(std::sync::Arc::new(log));
        self
    }
}

// The fast path consumes the input at preparation. Reviewed calls can
// still change their arguments and bind metadata only on launch.
type PreparedCall = (PreparedTool, Option<crate::ToolCompletion>);

impl Resources {
    fn prepare(
        &self,
        (tools, call): (&super::Tools, ToolCall),
        at: (u32, u32),
        cancel: Cancel,
    ) -> Result<PreparedCall, Error> {
        let tool = tools
            .get(call.name())
            .ok_or_else(|| Error::host("missing tool handle"))?;
        let mut review = call.review(at, cancel)?;
        review.context.logger.clone_from(&self.handlers.logger);
        let metadata = Some(review.context.completion(tool.metadata(&review.args)));
        Ok((tool.prepare(review.args, review.context)?, metadata))
    }
}

impl Group {
    fn catalog<'a>(&'a self, host: &'a Resources) -> &'a super::Tools {
        self.overrides.as_deref().unwrap_or(&host.tools)
    }
    pub(super) async fn review(&mut self, host: &Resources, review: &mut super::callbacks::Review) -> Completion {
        let slot = review.slot;
        let decision = self.requests.advance(review).await;
        review.request.answer(decision, |args| self.revise(host, slot, args))
    }
    pub(super) async fn permission(
        &mut self,
        host: &Resources,
        work: &mut super::callbacks::PermissionWork,
    ) -> Completion {
        let decision = work.reply.as_mut().await;
        work.review.answer(decision, |args| self.revise(host, work.slot, args))
    }
    fn revise(&mut self, host: &Resources, slot: SlotId, args: serde_json::Value) -> bool {
        let Some((call, _)) = self.requests.calls.get_mut(&slot) else {
            return false;
        };
        let mut replacement = call.clone();
        replacement.args = args;
        let Ok(work) = super::program::prepare(
            (host, self.overrides.as_deref().unwrap_or(&host.tools)),
            (slot, &mut replacement),
            &mut self.programs,
            &|| true,
        ) else {
            return false;
        };
        *call = replacement;
        self.prepared.insert(slot, (work, None));
        true
    }

    fn prepare(
        &mut self,
        host: &Resources,
        (slot, call, exclusive): (SlotId, ToolCall, bool),
        (at, cancel): ((u32, u32), Cancel),
    ) -> Result<PreparedCall, Error> {
        if !host.handlers.reviews_tools()
            && !host.handlers.tool_hooks()
            && self.programs.is_none()
            && self.parent.is_none()
        {
            return host.prepare((self.catalog(host), call), at, cancel);
        }
        let mut review = call.review(at, cancel)?;
        review.context.logger.clone_from(&host.handlers.logger);
        review.context.parent_call_id.clone_from(&self.parent);
        let work = super::program::prepare(
            (host, self.overrides.as_deref().unwrap_or(&host.tools)),
            (slot, &mut review),
            &mut self.programs,
            &|| exclusive,
        )?;
        self.requests.calls.insert(slot, (review, call.into_raw_arguments()));
        Ok((work, None))
    }

    pub(super) fn dispatch(
        &mut self,
        host: &Resources,
        effect: Effect,
        (cancel, replies): (Cancel, &mut Vec<Completion>),
    ) -> Result<Option<Pending>, Error> {
        match effect {
            Effect::ExecuteTool {
                id, call, step, turn, ..
            } => {
                match host.prepare((self.catalog(host), call), (turn, step), cancel) {
                    Ok(tool) => return Ok(Some(Pending::Execute(id, tool))),
                    Err(error) => replies.push(Completion::executed(id, Err(error))),
                }
                Ok(None)
            }
            Effect::PrepareTool {
                id,
                mode,
                mode_if_matched,
                slot,
                call,
                step,
                turn,
                ..
            } => {
                let fixed = mode.is_some() && host.handlers.matches_any(&mode_if_matched, call.name())?;
                let mode =
                    self.prepare(host, (slot, call, fixed), ((turn, step), cancel))
                        .map(|(mut tool, metadata)| {
                            tool.classify_policy(fixed);
                            let mode = tool.mode;
                            self.prepared.insert(slot, (tool, metadata));
                            mode
                        });
                replies.push(Completion::prepared(id, slot, mode));
                Ok(None)
            }
            Effect::StartTool {
                id,
                slot,
                deadline,
                around,
                retain,
                settle,
                ..
            } => {
                let timed = retain.is_some() && host.handlers.tool_hooks();
                self.launch(slot, (deadline, around, timed), host)?;
                if retain.is_none() {
                    self.requests.calls.remove(&slot);
                }

                Ok(Some(match settle {
                    Some(slots) => Pending::Settle(id, slots),
                    None => Pending::Started(id),
                }))
            }
            Effect::SettleTools { id, slots, .. } => Ok(Some(Pending::Settle(id, slots))),
            effect => match effect.callback()? {
                crate::core::run_engine::agent::Callback::ParseHook(id, slot, args) => {
                    replies.push(Completion::hook_parsed(id, slot, self.revise(host, slot, args)));
                    Ok(None)
                }
                other => self.requests.dispatch(host, other),
            },
        }
    }

    fn launch(
        &mut self,
        slot: SlotId,
        (deadline, around, timed): (Option<ToolDeadline>, Option<Vec<PolicyId>>, bool),
        host: &Resources,
    ) -> Result<(), Error> {
        let (work, prepared) = self
            .prepared
            .remove(&slot)
            .ok_or_else(|| Error::host("unknown tool slot"))?;
        let pipeline = self.timers.get_mut(&slot).map(|timer| timer.start());
        let clock = if let Some(port) = self.programs.as_mut() {
            let limit = pipeline
                .map(|at| at.saturating_duration_since(tokio::time::Instant::now()))
                .or_else(|| deadline.filter(|d| d.pauses_for_person()).map(|d| d.duration()));
            port.launch(slot, limit)?
        } else {
            None
        };
        let mut alarm = clock.as_ref().map(super::program::Outer::alarm);
        if let Some(timer) = self.timers.get_mut(&slot) {
            timer.program = clock;
        }
        let review = self.requests.calls.get(&slot).map(|(review, _)| review);
        let mut metadata = prepared.or_else(|| {
            let call = review?;
            let author = self.catalog(host).get(&call.tool_name)?.metadata(&call.args);
            Some(call.context.completion(author))
        });
        let limit = deadline;
        let (work, deadline) = bodies::launch(work, deadline, around, (host, review, &mut metadata))?;
        let pipeline = pipeline.map(|at| alarm.take().unwrap_or_else(|| Box::pin(tokio::time::sleep_until(at))));
        let timer = alarm.or_else(|| deadline.map(sleep));
        self.running.insert(
            slot,
            Body {
                work: Some(work),
                metadata: metadata.map(|meta| (meta, limit)),
                pipeline,
                timer,
                ready: None,
                started: timed.then(tokio::time::Instant::now),
                elapsed: None,
            },
        );
        Ok(())
    }

    pub(super) async fn started(&mut self, id: EffectId) -> Completion {
        poll_fn(|cx| {
            for (&slot, body) in &mut self.running {
                body.poll(slot, cx);
            }
            Poll::Ready(Completion::ToolStarted { id })
        })
        .await
    }

    pub(super) async fn settle(&mut self, id: EffectId, slots: &[SlotId]) -> Result<Completion, Error> {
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
            .iter()
            .filter_map(|slot| {
                let body = self.running.remove(slot)?;
                if let Some(elapsed) = body.elapsed {
                    self.requests.durations.insert(*slot, elapsed);
                }
                body.ready
            })
            .collect();
        Ok(Completion::ToolsSettled { id, results })
    }
}
