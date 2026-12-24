//! Resolve post-tool waves after the application interceptor and before publication.
use super::{
    Decision, Event, HostValue, Resolution,
    admission::Delivery,
    dispatch::{Reply, Wave},
};
use crate::{
    model::ContentBlock,
    run_engine::{AgentRun, Fault, ModelFailure, Reason, Step, tool_after::Review, tool_post::Decision as Post},
};
use serde_json::{Value, json};
use std::{collections::BTreeMap, ops::ControlFlow};

type Replacements = BTreeMap<HostValue, Vec<ContentBlock>>;

impl AgentRun {
    pub(in crate::run_engine) fn observes_tool_results(&self) -> bool {
        self.lifecycle
            .as_ref()
            .is_some_and(|run| run.registry.has(Event::PostToolUse) || run.registry.has(Event::PostToolUseFailure))
    }

    pub(in crate::run_engine) fn observes_tool_batch(&self) -> bool {
        self.lifecycle
            .as_ref()
            .is_some_and(|run| run.registry.has(Event::PostToolBatch))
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

    pub(in crate::run_engine) fn merge_review(
        &mut self,
        step: &mut Step,
        review: Review,
        reply: Option<Reply>,
    ) -> Result<Option<Review>, Fault> {
        let wave = self.lifecycle.as_mut().and_then(|run| run.result_wave.take());
        let Review::Return { value } = review else {
            return Ok(Some(review));
        };
        let (wave, mut reply) = match (wave, reply) {
            (Some(wave), Some(reply)) => (wave, reply),
            (None, None) => return Ok(Some(Review::Return { value })),
            _ => return Err(Fault::CompletionKind),
        };
        let replacements = validate_replacements(&mut reply)?;
        let output = self.resolve_result_wave(step, wave, reply)?;
        if let Some(message) = output.stop {
            self.stop_from_hook(step, message);
            return Ok(None);
        }
        let value = review_decision(value, output, replacements)?;
        Ok(Some(Review::Return { value }))
    }

    pub(in crate::run_engine) fn accept_batch_wave(
        &mut self,
        step: &mut Step,
        reply: Option<Reply>,
    ) -> Result<bool, Fault> {
        let wave = self.lifecycle.as_mut().and_then(|run| run.result_wave.take());
        let (wave, reply) = match (wave, reply) {
            (Some(wave), Some(reply)) => (wave, reply),
            (None, None) => return Ok(true),
            _ => return Err(Fault::CompletionKind),
        };
        let output = self.resolve_result_wave(step, wave, reply)?;
        let blocked = match output.decision {
            Some((Decision::Block, reason)) => Some(reason.unwrap_or_else(|| "tool batch blocked by hook".into())),
            _ => None,
        };
        if let Some(message) = output.stop.or(blocked) {
            self.stop_from_hook(step, message);
            return Ok(false);
        }
        Ok(true)
    }

    pub(super) fn stop_from_hook(&mut self, step: &mut Step, message: String) {
        self.finish(
            step,
            Reason::Error {
                failure: ModelFailure::local("LIFECYCLE_HOOK_STOP", message),
            },
        );
    }

    fn resolve_result_wave(&mut self, step: &mut Step, wave: Wave, reply: Reply) -> Result<Resolution, Fault> {
        let event = wave.event;
        let mut delivery = Delivery::default();
        delivery.copy_failed = reply.copy_failed;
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
        let Ok(output) = &mut receipt.result.output else {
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
            receipt.result.output = Err("invalid hook result attachment".into());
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
use crate::run_engine::tool_policy_driver::Transition;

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

    pub(in crate::run_engine) fn record_child_policy(
        &self,
        delivery: Option<Delivery>,
        transition: &Transition,
    ) -> Result<(), Fault> {
        let stop = match transition {
            Transition::LifecycleStopped(message) => Some(message.clone()),
            _ => None,
        };
        if delivery.is_some() || stop.is_some() {
            self.child_deliveries
                .lock()
                .map_err(|_| Fault::HostFailure)?
                .push((delivery.unwrap_or_default(), stop));
        }
        Ok(())
    }

    pub(in crate::run_engine) fn child_review(
        &self,
        wave: Wave,
        mut reply: Reply,
        value: Post,
    ) -> Result<ControlFlow<String, Review>, Fault> {
        let replacements = validate_replacements(&mut reply)?;
        let mut delivery = Delivery::default();
        delivery.copy_failed = reply.copy_failed;
        let event = wave.event;
        let (mut result, _) = self.settle(wave, reply).map_err(|_| Fault::CompletionKind)?;
        let stop = result.stop.take();
        let decision = Resolution {
            decision: result.decision.take(),
            result: result.result.take(),
            ..Default::default()
        };
        delivery.append(event, result);
        self.child_deliveries
            .lock()
            .map_err(|_| Fault::HostFailure)?
            .push((delivery, stop.clone()));
        if let Some(message) = stop {
            return Ok(ControlFlow::Break(message));
        }
        Ok(ControlFlow::Continue(Review::Return {
            value: review_decision(value, decision, replacements)?,
        }))
    }
}

impl AgentRun {
    pub(in crate::run_engine) fn deliver_child_hooks(&mut self, step: &mut Step) -> Result<bool, Fault> {
        let Some(run) = self.lifecycle.as_ref() else {
            return Ok(false);
        };
        let deliveries = std::mem::take(&mut *run.registry.child_deliveries.lock().map_err(|_| Fault::HostFailure)?);
        for (delivery, stop) in deliveries {
            self.accept_tool_hooks(step, delivery)?;
            if let Some(message) = stop {
                self.stop_from_hook(step, message);
                return Ok(true);
            }
        }
        Ok(false)
    }
}
