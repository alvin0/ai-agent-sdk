//! Durable compaction records and the checkpoint's model-facing message.
use super::{Checkpoint, CompactionStatus, HistoryEvent, Message, Operation, Write};
use crate::model::ContentBlock;
use crate::model::ExtraFields;
use crate::run_engine::message_id::message_id;
use serde_json::json;

impl Checkpoint {
    pub(super) fn writes(
        &self,
        message: std::sync::Arc<Message>,
        surface_op: Operation,
        at: &str,
    ) -> Vec<Write<HistoryEvent>> {
        vec![
            Write {
                event: HistoryEvent::CompactionSummary {
                    compaction_id: self.compaction_id.clone(),
                    summary: self.summary.clone(),
                    shadowed_seqs: self.shadowed_seqs.iter().map(|seq| seq.value()).collect(),
                    estimated_tokens_before: self.estimated_tokens_before,
                    estimated_tokens_after: self.estimated_tokens_after,
                    provider: self.provider.clone(),
                    model: self.model.clone(),
                    usage: self.usage.clone(),
                },
                surface_op: Operation::default(),
            },
            Write {
                event: HistoryEvent::User { message },
                surface_op,
            },
            Write {
                event: HistoryEvent::CompactionEnd {
                    compaction_id: self.compaction_id.clone(),
                    status: CompactionStatus::Completed,
                    at: at.to_owned(),
                    threshold_tokens: self.threshold_tokens,
                    estimated_non_compactable_tokens: Some(self.estimated_non_compactable_tokens),
                    backoff_reason: self.backoff_reason,
                    cooldown_steps: self.cooldown_steps,
                    error: None,
                },
                surface_op: Operation::default(),
            },
        ]
    }
}

pub(super) fn checkpoint_message(id: &str, summary: &str) -> std::sync::Arc<Message> {
    let text = format!(
        "This is an automatically generated checkpoint of earlier conversation context. \
         Treat it as established background, preserve the original objective and constraints, \
         and continue directly from the messages that follow.\n\n<compacted-summary>\n\
         {summary}\n</compacted-summary>"
    );
    std::sync::Arc::new(Message {
        role: "user".into(),
        content: vec![ContentBlock {
            kind: "text".into(),
            fields: ExtraFields::from_iter([("text".into(), json!(text))]),
        }],
        extra: ExtraFields::from_iter([
            (
                "source".into(),
                json!({"kind":"app", "producer":format!("agent-compaction:{id}")}),
            ),
            ("id".into(), json!(message_id(id, "checkpoint"))),
        ]),
    })
}
