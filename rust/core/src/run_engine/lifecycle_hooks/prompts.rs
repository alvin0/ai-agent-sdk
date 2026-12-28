//! Assign retained prompts a stable inspection identity across a session.
use crate::{model::Message, run_engine::history_log::human_input};
use serde_json::Value;
use std::{
    collections::{BTreeSet, VecDeque},
    sync::Arc,
};

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(in crate::run_engine) struct PromptId(String);

impl PromptId {
    fn of(message: &Message) -> Option<Self> {
        let id = message.extra.get("id")?.as_str()?;
        Some(Self(id.into()))
    }
}

pub(in crate::run_engine) struct StoredPrompt {
    pub(in crate::run_engine) id: PromptId,
    pub(in crate::run_engine) row: usize,
    pub(in crate::run_engine) message: Arc<Message>,
    pub(in crate::run_engine) rewritten: bool,
}

impl StoredPrompt {
    pub(super) fn original_id(&self) -> &str {
        &self.id.0
    }

    pub(in crate::run_engine) fn matches(&self, original: &Message) -> bool {
        PromptId::of(original).as_ref() == Some(&self.id)
    }
}

/// Mark an inspection only when its checked reply arrives. A blocked prompt
/// must be inspected again if it is still present on the next invocation.
#[derive(Clone, Default)]
pub(in crate::run_engine) struct Inspections {
    checked: Arc<std::sync::Mutex<BTreeSet<PromptId>>>,
}

impl Inspections {
    fn seen(&self) -> std::sync::MutexGuard<'_, BTreeSet<PromptId>> {
        self.checked.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    pub(in crate::run_engine) fn pending(&self, history: &[Arc<Message>]) -> VecDeque<StoredPrompt> {
        let seen = self.seen();
        history
            .iter()
            .enumerate()
            .skip(
                history
                    .iter()
                    .rposition(|message| message.role == "assistant")
                    .map_or(0, |index| index + 1),
            )
            .filter(|(_, message)| human_input(message))
            .filter_map(|(row, message)| {
                let id = PromptId::of(message)?;
                (!seen.contains(&id)).then(|| StoredPrompt {
                    id,
                    row,
                    message: message.clone(),
                    rewritten: false,
                })
            })
            .collect()
    }

    pub(in crate::run_engine) fn checked(&mut self, prompt: &StoredPrompt) -> bool {
        let first = self.seen().insert(prompt.id.clone());
        self.check_submitted(&prompt.message);
        first
    }

    pub(in crate::run_engine) fn check_submitted(&mut self, message: &Message) {
        if let Some(id) = PromptId::of(message) {
            self.seen().insert(id);
        }
    }

    #[cfg(test)]
    fn reset(&mut self) {
        self.seen().clear();
    }
}

pub(in crate::run_engine) fn replace_prompt(message: &mut Message, prompt: String) {
    let first_text = message
        .content
        .iter()
        .position(|block| block.kind == "text")
        .unwrap_or_default();
    message.content.retain(|block| block.kind != "text");
    message.content.insert(
        first_text,
        crate::model::ContentBlock {
            kind: "text".into(),
            fields: crate::model::ExtraFields::from_iter([("text".into(), Value::String(prompt))]),
        },
    );
}

pub(in crate::run_engine) fn rewritten_prompt(mut message: Arc<Message>, id: String) -> Arc<Message> {
    let extra = &mut Arc::make_mut(&mut message).extra;
    extra.retain(|key, _| key == "source");
    extra.insert("id".into(), Value::String(id));
    message
}

#[cfg(test)]
mod tests {
    use super::{Arc, Inspections, Message, replace_prompt};
    use serde_json::json;

    #[test]
    fn reordering_retained_prompts_does_not_inspect_them_again() -> Result<(), Box<dyn std::error::Error>> {
        let text = |id, source| -> Result<Arc<Message>, serde_json::Error> {
            serde_json::from_value(json!({
                "role":"user", "id":id, "source":{"kind":source},
                "content":[{"type":"text","text":id}]
            }))
        };
        let first = text("first", "user")?;
        let second = text("second", "user")?;
        let synthetic = text("context", "app")?;
        let mut inspections = Inspections::default();
        let mut initial = inspections.pending(&[first.clone(), synthetic.clone()]);
        let mut prompt = initial.pop_front().ok_or("missing retained message")?;
        assert!(initial.is_empty());
        assert_eq!(prompt.row, 0);
        replace_prompt(Arc::make_mut(&mut prompt.message), "clean".into());
        assert!(inspections.checked(&prompt));
        inspections.check_submitted(&second);
        assert!(inspections.pending(&[synthetic, second, prompt.message]).is_empty());
        inspections.reset();
        assert_eq!(inspections.pending(&[first]).len(), 1);
        Ok(())
    }
}
