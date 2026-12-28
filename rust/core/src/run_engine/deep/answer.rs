//! Resolve the self-check at the terminal gate and retain any earlier draft.
use super::{StopFacts, run::Run};
use crate::{
    model::{ContentBlock, ExtraFields, Message},
    provider_http::policy::js_trim,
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
    /// Whether the last reply of the model was the marker that keeps the earlier answer.
    pub(in crate::run_engine) fn replied_marker(&self) -> bool {
        self.deep.as_ref().is_some_and(|run| run.marker_reply)
    }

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
            // A lead with a message goes on. Without one, it waits for its workers.
            yielded: run.waiting_for_workers() && self.injected.count() == 0,
            continued: false,
            completed: matches!(reason, Reason::Completed),
            can_continue: can_continue && self.token_stop.is_none(),
            marker_reply: run.marker_reply,
            left: run.left,
        };
        let text = if run.request_generation == run.generation {
            &self.text
        } else {
            ""
        };
        let Some(prompt) = run.gate.next(text, run.generation, facts) else {
            return Ok(false);
        };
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
        if self.injected.consumer && !step.events.is_empty() {
            self.hear(step, crate::run_engine::listening::Moment::FollowUp)?;
        } else {
            self.next_model(step)?;
        }
        Ok(true)
    }

    pub(in crate::run_engine) fn keep_interrupted_draft(&self, blocks: &[ContentBlock]) -> bool {
        self.deep.as_ref().is_some_and(|run| {
            super::marker::prefix(blocks)
                || (run.gate.retained_draft().is_some()
                    && run.gate.completion().is_some()
                    && blocks.iter().all(|block| block.kind == "reasoning"))
        })
    }

    pub(in crate::run_engine) fn publish_deep_marker(
        &mut self,
        step: &mut Step,
        draft: AssistantDraft,
    ) -> Result<(), Fault> {
        let (previous, kept) = self.deep.as_mut().map_or((None, String::new()), |run| {
            run.marker_reply = true;
            let kept = run.gate.retained_draft().unwrap_or_default().to_owned();
            (run.shown.clone(), kept)
        });
        step.marker_reply = true;
        let raw = if draft.assembly.blocks.is_empty() {
            None
        } else {
            let position = step.history.len();
            Some((position, self.record_assistant(step, draft)))
        };
        self.text = kept.into();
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
        self.announce_assistant(step, replacement);
        Ok(())
    }

    /// The reader sees this answer now. Behind an accepted self-check it takes the place of the
    /// answer before it.
    pub(in crate::run_engine) fn show_answer(&mut self, step: &mut Step, message: &std::sync::Arc<Message>) {
        let Some(run) = &mut self.deep else { return };
        let says = |block: &ContentBlock| {
            let text = block.fields.get("text").and_then(Value::as_str);
            block.kind == "text" && text.is_some_and(|text| !js_trim(text).is_empty())
        };
        if message.content.iter().any(|block| block.kind == "tool-call") || !message.content.iter().any(says) {
            return;
        }
        let Some(id) = message_id(message) else { return };
        let previous = run.shown.replace(id.to_owned());
        if self.config.emit_events
            && run.gate.completion().is_some()
            && let Some(from_message_id) = previous
        {
            step.events.push(Event::AssistantReplacement {
                from_message_id,
                message: (**message).clone(),
            });
        }
    }

    fn marker_answer_message(&mut self, raw: Vec<ContentBlock>) -> std::sync::Arc<Message> {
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
