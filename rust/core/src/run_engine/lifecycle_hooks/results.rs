//! Resolve post-tool waves after the application interceptor and before publication.
use super::{
    Decision, Event, HostValue, Resolution,
    admission::Delivery,
    dispatch::{Reply, Wave},
};
use crate::{
    model::ContentBlock,
    run_engine::{AgentRun, BatchCall, Effect, Fault, Step, tool_after::Review, tool_post::Decision as Post},
};
use serde_json::{Value, json};
use std::{collections::BTreeMap, ops::ControlFlow};

type Replacements = BTreeMap<HostValue, Vec<ContentBlock>>;

/// What the hooks of a tool batch read besides its calls.
#[derive(Clone, Copy, Debug, serde::Serialize)]
pub struct Position {
    pub(super) turn: u32,
    pub(super) step: u32,
}

impl AgentRun {
    pub(in crate::run_engine) fn observes_tool_results(&self) -> bool {
        self.lifecycle
            .as_ref()
            .is_some_and(|run| run.registry.has(Event::PostToolUse) || run.registry.has(Event::PostToolUseFailure))
    }

    pub(in crate::run_engine) fn observes_tool_batch(&self) -> bool {
        self.lifecycle.as_ref().is_some_and(|run| {
            run.registry.has(Event::PostToolBatch)
                || (run.registry.catalog.get().is_some() && run.registry.has(Event::InstructionsLoaded))
        })
    }

    pub(in crate::run_engine) fn issue_result_wave(&mut self, name: Option<(&str, bool)>) -> Option<Wave> {
        let run = self.lifecycle.as_mut()?;
        let (event, subject) = match name {
            Some((tool, false)) => (Event::PostToolUse, Some(tool)),
            Some((tool, true)) => (Event::PostToolUseFailure, Some(tool)),
            None => (Event::PostToolBatch, None),
        };
        let wave = run.registry.wave(event, subject);
        run.result_wave.clone_from(&wave);
        wave
    }

    /// Tell the hooks about the calls of a finished batch.
    pub(in crate::run_engine) fn announce_batch(
        &mut self,
        step: &mut Step,
        calls: Vec<BatchCall>,
        late: bool,
    ) -> Result<(), Fault> {
        let hook = self.issue_result_wave(None);
        step.effects.push(Effect::AfterToolBatch {
            id: self.next_id()?,
            late,
            position: self.observes_tool_batch().then_some(Position {
                turn: self.config.turn,
                step: self.steps,
            }),
            hook,
            invoke: self.config.hooks.after_tool_batch,
            calls,
        });
        Ok(())
    }

    pub(in crate::run_engine) fn merge_review(
        &mut self,
        step: &mut Step,
        review: Review,
        reply: Option<Reply>,
    ) -> Result<Review, Fault> {
        let wave = self.lifecycle.as_mut().and_then(|run| run.result_wave.take());
        let Review::Return { value } = review else {
            return Ok(review);
        };
        let (wave, mut reply) = match (wave, reply) {
            (Some(wave), Some(reply)) => (wave, reply),
            (None, None) => return Ok(Review::Return { value }),
            _ => return Err(Fault::CompletionKind),
        };
        let replacements = validate_replacements(&mut reply)?;
        let output = self.resolve_result_wave(step, wave, reply)?;
        // The run goes on to the end of the batch. The call fails with the wish of the hook.
        let run = self.lifecycle.as_mut().ok_or(Fault::CompletionKind)?;
        if let Some(message) = &output.stop {
            run.stopped.get_or_insert_with(|| message.clone());
        }
        if let Some(message) = &run.stopped {
            return Ok(Review::Stopped(message.clone()));
        }
        let value = review_decision(value, output, replacements)?;
        Ok(Review::Return { value })
    }

    /// The hooks of a result did not start, so they do not count.
    pub(in crate::run_engine) fn forget_result_wave(&mut self) {
        if let Some(run) = &mut self.lifecycle {
            run.result_wave = None;
        }
    }

    /// The callbacks heard of a cancelled call, and nobody reads their answer. The hooks behind them
    /// count as cut off, unless a callback threw.
    pub(in crate::run_engine) fn review_cut_result(&mut self, review: Review) -> Review {
        let reached = !matches!(review, Review::Throw(_));
        let run = self.lifecycle.as_mut();
        let waves = run.and_then(|run| Some((run.result_wave.take()?, &run.registry)));
        let hooks = waves
            .filter(|_| reached)
            .map(|(wave, registry)| registry.cut_off(&wave));
        if let Some(hooks) = hooks {
            self.account_hooks(vec![hooks]);
        }
        review
    }

    pub(in crate::run_engine) fn accept_batch_wave(
        &mut self,
        step: &mut Step,
        reply: Option<Reply>,
    ) -> Result<bool, Fault> {
        let wave = self.lifecycle.as_mut().and_then(|run| run.result_wave.take());
        let (wave, reply) = match (wave, reply) {
            (Some(wave), Some(reply)) => (wave, reply),
            (None, None) => return Ok(!self.end_stopped_batch(step)),
            _ => return Err(Fault::CompletionKind),
        };
        let output = self.resolve_result_wave(step, wave, reply)?;
        let blocked = match output.decision {
            Some((Decision::Block, reason)) => Some(reason.unwrap_or_else(|| "tool batch blocked by hook".into())),
            _ => None,
        };
        if let Some(message) = self.lifecycle_stopped().or(output.stop).or(blocked) {
            self.stop_inside_hook(step, message);
            return Ok(false);
        }
        Ok(true)
    }

    /// End the run after a batch in which a hook asked to stop. The hook after the batch
    /// counted already.
    pub(in crate::run_engine) fn end_stopped_batch(&mut self, step: &mut Step) -> bool {
        let stopped = self.lifecycle_stopped();
        let stops = stopped.is_some();
        if let Some(message) = stopped {
            self.stop_inside_hook(step, message);
        }
        stops
    }

    pub(in crate::run_engine) fn lifecycle_stopped(&self) -> Option<String> {
        self.lifecycle.as_ref().and_then(|run| run.stopped.clone())
    }

    fn resolve_result_wave(&mut self, step: &mut Step, wave: Wave, reply: Reply) -> Result<Resolution, Fault> {
        let event = wave.event;
        let mut delivery = Delivery::default();
        let run = self.lifecycle.as_ref().ok_or(Fault::CompletionKind)?;
        let (mut output, _) = run.registry.settle(wave, reply).map_err(|_| Fault::CompletionKind)?;
        let decision = Resolution {
            stop: output.stop.take(),
            decision: output.decision.take(),
            result: output.result.take(),
            ..Resolution::default()
        };
        delivery.append(event, output);
        self.accept_tool_hooks(step, delivery)?;
        Ok(decision)
    }
}

fn review_decision(inner: Post, output: Resolution, mut replacements: Replacements) -> Result<Post, Fault> {
    if matches!(inner, Post::Block { .. }) {
        return Ok(inner);
    }
    if let Some((Decision::Block, reason)) = output.decision {
        let text = reason.unwrap_or_else(|| "tool result blocked by hook".into());
        return Ok(Post::Block {
            message_text: None,
            feedback: vec![ContentBlock {
                kind: "text".into(),
                fields: [("text".into(), json!(text))].into_iter().collect(),
            }],
            code: None,
        });
    }
    match output.result {
        Some(handle) => Ok(Post::Replace {
            message_text: None,
            content: replacements.remove(&handle).ok_or(Fault::CompletionKind)?,
            meta: None,
        }),
        None => Ok(inner),
    }
}

fn validate_replacements(reply: &mut Reply) -> Result<Replacements, Fault> {
    let mut replacements = Replacements::new();
    for receipt in &mut reply.receipts {
        if let Some(super::Returned::Typed(output)) = &mut receipt.result.output
            && let Some(blocks) = output.blocks.take()
        {
            if !crate::history::content::valid_attachment(&json!(blocks)) {
                receipt.result.output = None;
                continue;
            }
            let handle = HostValue(receipt.id.0);
            if replacements.insert(handle, blocks).is_some() {
                return Err(Fault::CompletionOrder);
            }
            continue;
        }
        let Some(super::Returned::Captured(output)) = &mut receipt.result.output else {
            continue;
        };
        let Some(input) = output.get_mut("updatedResult").and_then(Value::as_object_mut) else {
            continue;
        };
        let Some(blocks) = input.remove("blocks") else {
            return Err(Fault::CompletionKind);
        };
        let handle = serde_json::from_value(input.get("handle").ok_or(Fault::CompletionKind)?.clone())
            .map_err(|_| Fault::CompletionKind)?;
        if !crate::history::content::valid_attachment(&blocks) {
            receipt.result.output = None;
            continue;
        }
        let content = serde_json::from_value(blocks).map_err(|_| Fault::CompletionKind)?;
        if replacements.insert(handle, content).is_some() {
            return Err(Fault::CompletionOrder);
        }
    }
    Ok(replacements)
}

use super::dispatch::Registry;
use crate::run_engine::tool_policy::Notice;

impl Registry {
    pub(in crate::run_engine) fn child_result_wave(&self, name: &str, failed: bool) -> Option<Wave> {
        self.wave(
            if failed {
                Event::PostToolUseFailure
            } else {
                Event::PostToolUse
            },
            Some(name),
        )
    }

    pub(in crate::run_engine) fn keep_child_delivery(&self, delivery: Delivery) -> Result<(), Fault> {
        let mut kept = self.child_deliveries.lock().map_err(|_| Fault::HostFailure)?;
        kept.push(delivery);
        Ok(())
    }

    /// The hooks behind the callbacks of a child that its program left do not run any more.
    pub(in crate::run_engine) fn cut_off_child(&self, wave: &Wave) -> Result<(), Fault> {
        let mut delivery = Delivery::default();
        delivery.handled.push(self.cut_off(wave));
        self.keep_child_delivery(delivery)
    }

    /// The hooks that hear that a program asks a person.
    pub(in crate::run_engine) fn child_question(&self) -> Option<(Wave, Notice)> {
        let kind = "user-input-requested";
        let notice = Notice {
            notification_type: kind,
            message: "The agent requested user input".into(),
        };
        Some((self.wave(Event::Notification, Some(kind))?, notice))
    }

    /// Returns the reason of a handler that stopped the run.
    pub(in crate::run_engine) fn child_told(&self, wave: Wave, reply: Reply) -> Result<Option<String>, Fault> {
        let event = wave.event;
        let (mut result, _) = self.settle(wave, reply).map_err(|_| Fault::CompletionKind)?;
        let stop = result.stop.take();
        let mut delivery = Delivery::default();
        delivery.append(event, result);
        self.keep_child_delivery(delivery)?;
        Ok(stop)
    }

    pub(in crate::run_engine) fn child_review(
        &self,
        wave: Wave,
        mut reply: Reply,
        value: Post,
    ) -> Result<ControlFlow<String, Review>, Fault> {
        let replacements = validate_replacements(&mut reply)?;
        let mut delivery = Delivery::default();
        let event = wave.event;
        let (mut result, _) = self.settle(wave, reply).map_err(|_| Fault::CompletionKind)?;
        let stop = result.stop.take();
        let decision = Resolution {
            decision: result.decision.take(),
            result: result.result.take(),
            ..Default::default()
        };
        delivery.append(event, result);
        self.keep_child_delivery(delivery)?;
        if let Some(message) = stop {
            return Ok(ControlFlow::Break(message));
        }
        Ok(ControlFlow::Continue(Review::Return {
            value: review_decision(value, decision, replacements)?,
        }))
    }
}

impl AgentRun {
    pub(in crate::run_engine) fn deliver_child_hooks(&mut self, step: &mut Step) -> Result<(), Fault> {
        let Some(run) = self.lifecycle.as_ref() else {
            return Ok(());
        };
        let deliveries = std::mem::take(&mut *run.registry.child_deliveries.lock().map_err(|_| Fault::HostFailure)?);
        for delivery in deliveries {
            self.accept_tool_hooks(step, delivery)?;
        }
        Ok(())
    }
}
