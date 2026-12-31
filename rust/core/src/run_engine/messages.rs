//! A catalog capture can suspend a request and let callers append or
//! replace journal rows. Pin the exact projection until publication, copying
//! only on a concurrent edit or when a projection actually changes rows.
use crate::model::Message;
use std::{
    ops::{Deref, DerefMut},
    sync::{Arc, OnceLock},
};

// The journal, the projection and public events share one immutable body.
// Only an edit of a row copies it.
#[derive(Clone, Default, Debug)]
pub struct Messages(Arc<Transcript>, Option<usize>, Option<Arc<Prompt>>);

// The application can pin a request while a later turn appends. Keep one width
// on that exact immutable projection. The memory prompt is measured separately.
#[derive(Clone, Default, Debug)]
struct Transcript {
    rows: Vec<Arc<Message>>,
    prefix: (usize, u64),
    width: OnceLock<u64>,
    attachments: OnceLock<Attachments>,
}

fn message_width(message: &Message) -> Result<u64, super::Fault> {
    let size = super::wire::message_bytes(&message).map_err(|_| super::Fault::InvalidModelOutput)?;
    u64::try_from(size).map_err(|_| super::Fault::InvalidModelOutput)
}

/// Media kinds present in this projection. Text-only histories skip provider lookup.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Attachments {
    pub(super) image: bool,
    pub(super) document: bool,
}

impl Attachments {
    fn include(&mut self, message: &Message) {
        let mut found = crate::leaf::message::media::Inventory::default();
        for block in &message.content {
            found.include(block);
        }
        self.image |= found.images != 0;
        self.document |= found.documents;
    }
}

impl Messages {
    pub(super) fn attachments(&self) -> Attachments {
        let mut kinds = *self.0.attachments.get_or_init(|| {
            let mut found = Attachments::default();
            for row in &self.0.rows {
                found.include(row);
            }
            found
        });
        if let Some(head) = &self.2 {
            kinds.include(&head.message);
        }
        kinds
    }
}

impl Transcript {
    fn push(&mut self, message: Arc<Message>) {
        if let Some(width) = self.width.take() {
            self.prefix = (self.rows.len(), width);
        }
        if let Some(kinds) = self.attachments.get_mut() {
            kinds.include(&message);
        }
        self.rows.push(message);
    }

    // Stop at the first oversized message. A partial check cannot become a
    // complete width and is never carried over to a later, larger request.
    fn fits(&self, limit: u64) -> Result<bool, super::Fault> {
        if let Some(bytes) = self.width.get() {
            return Ok(*bytes <= limit);
        }
        let (count, mut bytes) = self.prefix;
        if bytes > limit {
            return Ok(false);
        }
        let tail = self.rows.get(count..).ok_or(super::Fault::InvalidModelOutput)?;
        for (offset, message) in tail.iter().enumerate() {
            let comma = u64::from(count != 0 || offset != 0);
            bytes = bytes.saturating_add(comma).saturating_add(message_width(message)?);
            if bytes > limit {
                return Ok(false);
            }
        }
        let _ = self.width.set(bytes);
        Ok(true)
    }
}

// The memory prompt has a different id on each request. It must not
// invalidate an otherwise append-only journal. Only consumers requiring a
// contiguous, editable projection materialize the complete sequence.
#[derive(Clone, Debug)]
struct Prompt {
    message: Arc<Message>,
    joined: OnceLock<Vec<Arc<Message>>>,
}

impl From<Vec<Arc<Message>>> for Messages {
    fn from(messages: Vec<Arc<Message>>) -> Self {
        Self(
            Arc::new(Transcript {
                rows: messages,
                ..Transcript::default()
            }),
            None,
            None,
        )
    }
}

impl FromIterator<Arc<Message>> for Messages {
    fn from_iter<T: IntoIterator<Item = Arc<Message>>>(iter: T) -> Self {
        Self::from(Vec::from_iter(iter))
    }
}

impl Deref for Messages {
    type Target = Vec<Arc<Message>>;
    fn deref(&self) -> &Self::Target {
        match &self.2 {
            Some(prompt) => prompt.joined.get_or_init(|| self.projected().cloned().collect()),
            None => &self.0.rows,
        }
    }
}

impl DerefMut for Messages {
    fn deref_mut(&mut self) -> &mut Self::Target {
        self.1 = self.1.map(|_| 0);
        if let Some(prompt) = self.2.take() {
            let Prompt { message, joined } = Arc::unwrap_or_clone(prompt);
            let rows = joined
                .into_inner()
                .unwrap_or_else(|| std::iter::once(message).chain(self.0.rows.iter().cloned()).collect());
            self.0 = Arc::new(Transcript {
                rows,
                ..Transcript::default()
            });
        }
        let transcript = Arc::make_mut(&mut self.0);
        transcript.prefix = (0, 0);
        transcript.width.take();
        transcript.attachments.take();
        &mut transcript.rows
    }
}

impl serde::Serialize for Messages {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.as_slice().serialize(serializer)
    }
}

impl Messages {
    pub(super) fn fits_request(&self, mut remaining: u64) -> Result<bool, super::Fault> {
        if let Some(prompt) = &self.2 {
            let head = message_width(&prompt.message)?.saturating_add(u64::from(!self.0.rows.is_empty()));
            let Some(tail) = remaining.checked_sub(head) else {
                return Ok(false);
            };
            remaining = tail;
        }
        self.0.fits(remaining)
    }

    pub(super) fn begin_projection(&mut self, enabled: bool) {
        self.1 = enabled.then_some(self.1.unwrap_or_default());
    }

    pub(super) fn with_prompt(mut self, prompt: Option<&Arc<Message>>) -> Self {
        self.1 = None;
        self.2 = prompt.map(|m| {
            Arc::new(Prompt {
                message: m.clone(),
                joined: OnceLock::new(),
            })
        });
        self
    }

    pub(super) fn projected(&self) -> impl DoubleEndedIterator<Item = &Arc<Message>> + Clone {
        self.2.iter().map(|head| &head.message).chain(self.0.rows.iter())
    }

    pub(super) fn projected_len(&self) -> usize {
        self.len()
    }

    pub(super) fn len(&self) -> usize {
        self.0.rows.len() + usize::from(self.2.is_some())
    }

    // Appends leave every previously delivered message intact. All other
    // mutable accesses invalidate the prefix through DerefMut above.
    pub(super) fn push(&mut self, message: Arc<Message>) {
        if self.2.is_some() {
            self.deref_mut().push(message);
        } else {
            Arc::make_mut(&mut self.0).push(message);
        }
    }

    pub(super) fn publish(&mut self, effects: &mut [super::Effect]) {
        if let [super::Effect::CheckpointModel { .. }] = effects {
            self.1 = self.1.map(|_| 0);
        }
        let Some(retained) = &mut self.1 else { return };
        if let [super::Effect::Model { messages, .. }] = effects {
            if Arc::ptr_eq(&messages.0, &self.0) {
                messages.1 = Some(*retained);
                *retained = self.0.rows.len();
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
        #[serde(skip_serializing_if = "<[Arc<Message>]>::is_empty")]
        head: &'a [Arc<Message>],
        messages: &'a [Arc<Message>],
    }
    let prefix = rows.1.filter(|n| *n > 0);
    let (head, history) = match (&rows.2, rows.1) {
        (Some(prompt), Some(_)) => (std::slice::from_ref(&prompt.message), rows.0.rows.as_slice()),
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

    fn projected(rows: &mut Messages, prompt: Option<&Arc<Message>>) -> serde_json::Result<Value> {
        let mut effects = [Effect::Model {
            id: EffectId(7),
            stage: ModelStage::Standard,
            messages: rows.clone().with_prompt(prompt),
        }];
        rows.publish(&mut effects);
        serde_json::to_value(effects)
    }

    #[test]
    fn width_follows_pinned_rows_appends_and_live_edits() -> Result<(), Box<dyn std::error::Error>> {
        let row = |text| {
            serde_json::from_value::<Arc<Message>>(json!({
                "role":"user","content":[{"type":"text","text":text}]
            }))
        };
        let verify = |messages: &Messages| -> Result<(), Box<dyn std::error::Error>> {
            let width = u64::try_from(super::super::wire::encode(messages)?.len() - 2)?;
            assert!(!messages.fits_request(width - 1)?);
            assert!(messages.fits_request(width)?);
            assert!(!messages.fits_request(width - 1)?);
            Ok(())
        };
        let mut history = Messages::from(vec![row("🦋")?]);
        verify(&history)?;
        let old = history.clone();
        history.push(row("second")?);
        history.push(row("third")?);
        assert_eq!(history.0.prefix.0, 1);
        verify(&history)?;
        verify(&old)?;
        verify(&history.clone().with_prompt(Some(&row("new prompt")?)))?;
        history.pop();
        assert_eq!(history.0.prefix, (0, 0));
        verify(&history)?;
        Ok(())
    }

    #[test]
    fn media_flags_follow_append_edit_and_request_specific_prefixes() -> serde_json::Result<()> {
        let text = json!({"role":"user","content":[{"type":"text","text":"hi"}],"id":"a"});
        let mut rows = Messages::from(vec![serde_json::from_value(text)?]);
        assert!(!rows.attachments().image);
        let original = rows.clone();
        let image = json!({"role":"user","content":[{"type":"image"}],"id":"img"});
        rows.push(serde_json::from_value(image)?);
        assert!(rows.attachments().image);
        assert!(!original.attachments().image);
        let document = json!({"role":"user","content":[{"type":"document"}],"id":"doc"});
        let with_prompt = rows.clone().with_prompt(Some(&serde_json::from_value(document)?));
        assert!(with_prompt.attachments().document);
        assert!(!rows.attachments().document);
        rows.pop();
        assert!(!rows.attachments().image);
        assert!(with_prompt.attachments().image);
        Ok(())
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
        let row = |id| serde_json::from_value::<Arc<Message>>(json!({"role":"user","content":[],"id":id}));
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
