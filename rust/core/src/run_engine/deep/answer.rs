//! Resolve the self-check at the terminal gate and retain any earlier draft.
use super::{Prompt, StopFacts, run::Run};
use crate::{
    model::{ContentBlock, ExtraFields, Message},
    run_engine::{AgentRun, Event, Fault, HistoryEvent, Reason, Step, protocol::HistoryTarget, turn::AssistantDraft},
};
use serde_json::{Value, json};

impl Run {
    pub(in crate::run_engine) fn start_model_text(&mut self) {
        self.marker_reply = false;
        self.request_generation = self.generation;
    }
}

impl AgentRun {
    pub(in crate::run_engine) fn deep_follow_up(
        &mut self,
        step: &mut Step,
        reason: &Reason,
        can_continue: bool,
    ) -> Result<bool, Fault> {
        let Some(run) = &mut self.deep else {
            return Ok(false);
        };
        let facts = StopFacts {
            yielded: run.waiting_for_workers(),
            continued: false,
            completed: matches!(reason, Reason::Completed),
            can_continue: can_continue && self.token_stop.is_none(),
            marker_reply: run.marker_reply,
        };
        let text = if run.request_generation == run.generation {
            &self.text
        } else {
            ""
        };
        let Some(prompt) = run.gate.next(text, run.generation, facts) else {
            return Ok(false);
        };
        if prompt == Prompt::HaveDraft {
            run.draft_id = self.history.last().and_then(message_id).map(str::to_owned);
        }
        let instruction = run.gate.prompt(prompt);
        let prompt = self.message(
            "user",
            vec![ContentBlock {
                kind: "text".into(),
                fields: ExtraFields::from_iter([("text".into(), json!(instruction))]),
            }],
            json!({ "kind": "app", "producer": "deep-mode-self-check" }),
        );
        step.history.push(HistoryEvent::User {
            message: prompt.clone(),
        });
        self.history.push(prompt);
        self.next_model(step)?;
        Ok(true)
    }

    pub(in crate::run_engine) fn keep_interrupted_draft(&self, blocks: &[ContentBlock]) -> bool {
        self.deep.as_ref().is_some_and(|run| {
            super::marker::prefix(blocks)
                || (run.draft_id.is_some()
                    && run.gate.completion().is_some()
                    && blocks.iter().all(|block| block.kind == "reasoning"))
        })
    }

    pub(in crate::run_engine) fn publish_deep_marker(
        &mut self,
        step: &mut Step,
        draft: AssistantDraft,
    ) -> Result<(), Fault> {
        let interrupted = draft.interrupted;
        let previous = self.deep.as_mut().and_then(|run| {
            run.marker_reply = true;
            run.draft_id
                .clone()
                .filter(|_| interrupted || run.gate.completion().is_some())
        });
        step.marker_reply = true;
        let raw = if draft.assembly.blocks.is_empty() {
            None
        } else {
            let position = step.history.len();
            Some((position, self.record_assistant(step, draft)))
        };
        self.text = Default::default();
        let restored = self.deep.as_ref().filter(|_| previous.is_some()).map(|run| {
            if interrupted {
                run.gate.retained_draft().unwrap_or_default().to_owned()
            } else {
                run.gate
                    .resolve_marker(crate::agent_mode::control_names::UNCHANGED_ANSWER_MARKER)
            }
        });
        self.text = restored.unwrap_or_default().into();
        let (position, blocks) = raw.map_or((None, Vec::new()), |(position, row)| {
            (Some(position), row.content.clone())
        });
        let replacement = self.marker_answer_message(blocks);

        if let Some(position) = position {
            step.replacements
                .push((step.history.len(), HistoryTarget::StepRow(position)));
            *self.history.last_mut().ok_or(Fault::CompletionOrder)? = replacement.clone();
        } else {
            self.history.push(replacement.clone());
        }
        let replacement = std::sync::Arc::new(replacement);
        step.history.push(HistoryEvent::Assistant {
            message: replacement.clone(),
            usage: None,
            interrupted: None,
            omitted_images: None,
        });
        if self.config.emit_events
            && let Some(previous) = previous
        {
            step.events.push(Event::AssistantReplacement {
                from_message_id: previous,
                message: (*replacement).clone(),
            });
        }
        self.emit_assistant(step, replacement);
        Ok(())
    }

    fn marker_answer_message(&mut self, raw: Vec<ContentBlock>) -> Message {
        let mut content: Vec<_> = raw.into_iter().filter(|block| block.kind == "reasoning").collect();
        content.push(ContentBlock {
            kind: "text".into(),
            fields: ExtraFields::from_iter([
                ("text".into(), json!(self.text)),
                ("phase".into(), json!("final-answer")),
            ]),
        });
        let producer = if self.text.is_empty() {
            "deep-mode-invalid-marker"
        } else {
            "deep-mode-kept-answer"
        };
        self.message("assistant", content, json!({ "kind": "app", "producer": producer }))
    }
}

pub(super) fn message_id(message: &Message) -> Option<&str> {
    message.extra.get("id").and_then(Value::as_str)
}
