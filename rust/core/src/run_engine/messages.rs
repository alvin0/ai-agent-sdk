//! A catalog capture can suspend a request and let callers append or
//! replace journal rows. Pin the exact projection until publication, copying
//! only on a concurrent edit or when a projection actually changes rows.
use crate::model::Message;
use std::{
    ops::{Deref, DerefMut},
    sync::{Arc, OnceLock},
};

#[derive(Clone, Default, Debug)]
pub struct Messages(Arc<Vec<Message>>, Option<usize>, Option<Box<Prompt>>, Option<Arc<Tail>>);

#[derive(Debug)]
struct Tail {
    message: Arc<Message>,
    joined: OnceLock<Vec<Message>>,
}

// The memory prompt has a different id on each request. It must not
// invalidate an otherwise append-only journal. Only consumers requiring a
// contiguous, editable projection materialize the complete sequence.
#[derive(Clone, Debug)]
struct Prompt {
    message: Message,
    joined: OnceLock<Vec<Message>>,
}

impl From<Vec<Message>> for Messages {
    fn from(messages: Vec<Message>) -> Self {
        Self(Arc::new(messages), None, None, None)
    }
}

impl FromIterator<Message> for Messages {
    fn from_iter<T: IntoIterator<Item = Message>>(iter: T) -> Self {
        Self::from(Vec::from_iter(iter))
    }
}

impl Deref for Messages {
    type Target = Vec<Message>;
    fn deref(&self) -> &Self::Target {
        match &self.2 {
            Some(prompt) => prompt.joined.get_or_init(|| self.projected().cloned().collect()),
            None => self.3.as_ref().map_or(&self.0, |tail| {
                tail.joined.get_or_init(|| self.projected().cloned().collect())
            }),
        }
    }
}

impl DerefMut for Messages {
    fn deref_mut(&mut self) -> &mut Self::Target {
        self.1 = self.1.map(|_| 0);
        self.flush_tail();
        if let Some(prompt) = self.2.take() {
            let Prompt { message, joined } = *prompt;
            self.0 = Arc::new(
                joined
                    .into_inner()
                    .unwrap_or_else(|| std::iter::once(message).chain(self.0.iter().cloned()).collect()),
            );
        }
        Arc::make_mut(&mut self.0)
    }
}

impl serde::Serialize for Messages {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.as_slice().serialize(serializer)
    }
}

impl Messages {
    pub(super) fn begin_projection(&mut self, enabled: bool) {
        self.1 = enabled.then_some(self.1.unwrap_or_default());
    }

    pub(super) fn with_prompt(mut self, prompt: Option<&Message>) -> Self {
        self.flush_tail();
        self.1 = None;
        self.2 = prompt.map(|m| {
            Box::new(Prompt {
                message: m.clone(),
                joined: OnceLock::new(),
            })
        });
        self
    }

    pub(super) fn projected(&self) -> impl DoubleEndedIterator<Item = &Message> + Clone {
        self.2
            .iter()
            .map(|head| &head.message)
            .chain(self.0.iter())
            .chain(self.3.iter().map(|t| t.message.as_ref()))
    }

    pub(super) fn projected_len(&self) -> usize {
        self.len()
    }

    pub(super) fn len(&self) -> usize {
        self.0.len() + usize::from(self.2.is_some()) + usize::from(self.3.is_some())
    }

    // The journal, response and projection pin the same immutable assistant.
    // Only an edit or a later contiguous model request needs an owned row.
    pub(super) fn push_assistant(&mut self, message: &Arc<Message>) {
        if self.2.is_none()
            && message.content.iter().any(|b| {
                b.fields
                    .get("text")
                    .and_then(|v| v.as_str())
                    .is_some_and(|s| s.len() >= super::text::LARGE)
            })
        {
            self.flush_tail();
            self.3 = Some(Arc::new(Tail {
                message: message.clone(),
                joined: OnceLock::new(),
            }));
        } else {
            self.push(message.as_ref().clone());
        }
    }

    fn flush_tail(&mut self) {
        if let Some(tail) = self.3.take() {
            Arc::make_mut(&mut self.0).push(tail.message.as_ref().clone());
        }
    }

    // Appends leave every previously delivered message intact. All other
    // mutable accesses invalidate the prefix through DerefMut above.
    pub(super) fn push(&mut self, message: Message) {
        self.flush_tail();
        if self.2.is_some() {
            self.deref_mut().push(message);
        } else {
            Arc::make_mut(&mut self.0).push(message);
        }
    }

    pub(super) fn append(&mut self, messages: &mut Vec<Message>) {
        if !messages.is_empty() {
            self.flush_tail();
            if self.2.is_some() {
                self.deref_mut().append(messages);
            } else {
                Arc::make_mut(&mut self.0).append(messages);
            }
        }
    }

    pub(super) fn publish(&mut self, effects: &mut [super::Effect]) {
        if let [super::Effect::CheckpointModel { .. }] = effects {
            self.1 = self.1.map(|_| 0);
        }
        let Some(retained) = &mut self.1 else { return };
        if let [super::Effect::Model { messages, .. }] = effects {
            if Arc::ptr_eq(&messages.0, &self.0) && self.3.is_none() && messages.3.is_none() {
                messages.1 = Some(*retained);
                *retained = self.0.len();
            } else {
                // A hook, pruning or pairing created a separate projection.
                messages.1 = None;
                *retained = 0;
            }
        }
    }
}

pub(super) fn model<S: serde::Serializer>(rows: &Messages, serializer: S) -> Result<S::Ok, S::Error> {
    use serde::Serialize;
    #[derive(Serialize)]
    struct Projection<'a> {
        #[serde(skip_serializing_if = "Option::is_none")]
        prefix: Option<usize>,
        #[serde(skip_serializing_if = "<[Message]>::is_empty")]
        head: &'a [Message],
        messages: &'a [Message],
    }
    let prefix = rows.1.filter(|n| *n > 0);
    let (head, history) = match (&rows.2, rows.1) {
        (Some(prompt), Some(_)) => (std::slice::from_ref(&prompt.message), rows.0.as_slice()),
        _ => (&[][..], rows.as_slice()),
    };
    Projection {
        prefix,
        head,
        messages: history.get(prefix.unwrap_or_default()..).unwrap_or_default(),
    }
    .serialize(serializer)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::run_engine::{Effect, EffectId, ModelStage};
    use serde_json::{Value, json};

    fn packet(rows: &mut Messages) -> serde_json::Result<Value> {
        projected(rows, None)
    }

    fn projected(rows: &mut Messages, prompt: Option<&Message>) -> serde_json::Result<Value> {
        let mut effects = [Effect::Model {
            id: EffectId(7),
            stage: ModelStage::Standard,
            messages: rows.clone().with_prompt(prompt),
        }];
        rows.publish(&mut effects);
        serde_json::to_value(effects)
    }

    #[test]
    fn reuse_only_an_unchanged_published_prefix() -> serde_json::Result<()> {
        let user = json!({"role":"user","content":[],"id":"1"});
        let next = json!({"role":"assistant","content":[],"id":"2"});
        let mut rows = Messages::from(vec![serde_json::from_value(user.clone())?]);
        rows.begin_projection(true);
        assert_eq!(packet(&mut rows)?.pointer("/0/messages"), Some(&json!([user])));
        rows.push(serde_json::from_value(next.clone())?);
        let delta = packet(&mut rows)?;
        assert_eq!(delta.pointer("/0/prefix"), Some(&json!(1)));
        assert_eq!(delta.pointer("/0/messages"), Some(&json!([next])));
        rows.reverse();
        let updated = packet(&mut rows)?;
        assert!(updated.pointer("/0/prefix").is_none());
        assert_eq!(updated.pointer("/0/messages"), Some(&json!([next, user])));
        rows.begin_projection(false);
        assert_eq!(packet(&mut rows)?, updated);
        Ok(())
    }

    #[test]
    fn memory_changes_do_not_invalidate_immutable_history() -> serde_json::Result<()> {
        let row = |id| serde_json::from_value::<Message>(json!({"role":"user","content":[],"id":id}));
        let mut rows = Messages::from(vec![row("a")?]);
        rows.begin_projection(true);
        let first = projected(&mut rows, Some(&row("one")?))?;
        assert_eq!(first.pointer("/0/head/0/id"), Some(&json!("one")));
        assert_eq!(first.pointer("/0/messages/0/id"), Some(&json!("a")));
        rows.push(row("b")?);
        rows.begin_projection(true);
        let next = projected(&mut rows, Some(&row("two")?))?;
        assert_eq!(next.pointer("/0/head/0/id"), Some(&json!("two")));
        assert_eq!(next.pointer("/0/prefix"), Some(&json!(1)));
        assert_eq!(next.pointer("/0/messages/0/id"), Some(&json!("b")));
        rows.reverse();
        let updated = projected(&mut rows, Some(&row("three")?))?;
        assert!(updated.pointer("/0/prefix").is_none());
        rows.begin_projection(false);
        let full = projected(&mut rows, Some(&row("four")?))?;
        assert!(full.pointer("/0/head").is_none());
        assert_eq!(full.pointer("/0/messages/0/id"), Some(&json!("four")));
        assert_eq!(full.pointer("/0/messages/1/id"), Some(&json!("b")));
        Ok(())
    }
}
