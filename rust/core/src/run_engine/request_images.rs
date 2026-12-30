//! Project the request copy in reverse chronological order. The journal keeps
//! the cumulative counts, so every session that uses it adds to the same ones.
use super::{
    Fault,
    image_text::{Placeholder, Texts},
    messages::Messages,
    wire::history_width,
};
use crate::model::{ContentBlock, Message};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};

#[derive(Clone, Copy, Default, Deserialize)]
pub(super) struct Counts {
    pub(super) images: usize,
    pub(super) saved: usize,
}

impl Counts {
    pub(super) const fn add(&mut self, more: Self) {
        self.images = self.images.saturating_add(more.images);
        self.saved = self.saved.saturating_add(more.saved);
    }
}

/// How many of the latest images stay, and the text for the others.
#[derive(Clone)]
pub(super) struct Window {
    pub(super) latest: u32,
    pub(super) placeholder: Placeholder,
}

impl Window {
    pub(super) fn new(latest: u32, placeholder: Placeholder) -> Result<Self, Fault> {
        super::retention::check_window(Some(f64::from(latest))).map_err(|_| Fault::InvalidConfig)?;
        Ok(Self { latest, placeholder })
    }
}

/// What a run does with the images of its requests.
#[derive(Clone, Default)]
pub(super) struct Requests {
    /// The journal has dropped these images. They are not in a request.
    pub(super) stored: Option<Window>,
    pub(super) limit: Option<(Window, Arc<Mutex<Counts>>)>,
}

impl Requests {
    pub(super) fn project(&self, messages: &mut Messages) -> Result<(), Fault> {
        if let Some(window) = &self.stored {
            project_request(messages, window)?;
        }
        if let Some((window, totals)) = &self.limit {
            let counts = project_request(messages, window)?;
            totals.lock().map_err(|_| Fault::CompletionOrder)?.add(counts);
        }
        Ok(())
    }
}

fn held(message: &Arc<Message>) -> usize {
    message.content.iter().map(images).sum()
}

fn excess_images<'a>(messages: impl Iterator<Item = &'a Arc<Message>>, window: &Window) -> Result<usize, Fault> {
    let latest = usize::try_from(window.latest).map_err(|_| Fault::InvalidConfig)?;
    Ok(crate::image_retention::excess(
        messages.map(held).sum::<usize>(),
        latest,
    ))
}

/// The host has the messages of the last request. A mutable borrow makes the
/// engine send all of them again, so borrow only to drop an image.
fn project_request(messages: &mut Messages, window: &Window) -> Result<Counts, Fault> {
    if excess_images(messages.projected(), window)? == 0 {
        return Ok(Counts::default());
    }
    project_images(messages, window)
}

/// Only a row that loses an image gets its own copy.
pub(super) fn project_images(messages: &mut [Arc<Message>], window: &Window) -> Result<Counts, Fault> {
    let mut excess = excess_images(messages.iter(), window)?;
    let mut totals = Counts::default();
    for message in messages {
        if excess == 0 {
            break;
        }
        if held(message) > 0 {
            let texts = window.placeholder.of(message)?;
            let counts = prune_blocks(&mut Arc::make_mut(message).content, excess, (&texts, 0))?;
            texts.follow(message, counts.images)?;
            excess = excess.saturating_sub(counts.images);
            totals.add(counts);
        }
    }
    Ok(totals)
}

/// Replace the first images, in the order in which an application reads them.
/// `before` images of the same message come before these blocks.
pub(super) fn prune_blocks(
    blocks: &mut [ContentBlock],
    excess: usize,
    (texts, before): (&Texts, usize),
) -> Result<Counts, Fault> {
    let mut projection = Projection {
        excess,
        counts: Counts::default(),
        texts,
        before,
    };
    for block in blocks {
        match block.kind.as_str() {
            "image" => {
                if let Some(text) = projection.omit(block, &block.fields)? {
                    block.kind = "text".into();
                    block.fields.clear();
                    block.fields.insert("text".into(), text.into());
                }
            }
            kind if container(kind) => projection.nested(block.fields.get_mut("content"))?,
            _ => {}
        }
    }
    Ok(projection.counts)
}

pub(super) fn image_count(event: &super::HistoryEvent) -> usize {
    let primary = event
        .message()
        .map_or(0, |message| message.content.iter().map(images).sum::<usize>());
    if let super::HistoryEvent::ToolResult { result, .. } = event {
        primary.saturating_add(result.additional_context.iter().map(images).sum())
    } else {
        primary
    }
}

fn container(kind: &str) -> bool {
    matches!(kind, "tool-result" | "native-tool-call")
}

pub(super) fn images(block: &ContentBlock) -> usize {
    if container(&block.kind) {
        nested_images(block.fields.get("content"))
    } else {
        usize::from(block.kind == "image")
    }
}

fn nested_images(content: Option<&Value>) -> usize {
    content
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(|item| match item.get("type").and_then(Value::as_str) {
            Some("image") => 1,
            Some(kind) if container(kind) => nested_images(item.get("content")),
            _ => 0,
        })
        .sum()
}

struct Projection<'a> {
    excess: usize,
    counts: Counts,
    texts: &'a Texts,
    before: usize,
}

impl Projection<'_> {
    /// The text for an image that does not stay.
    fn omit(&mut self, image: &impl Serialize, fields: &crate::model::ExtraFields) -> Result<Option<String>, Fault> {
        if self.counts.images == self.excess {
            return Ok(None);
        }
        let (_, before) = history_width(image).map_err(|_| Fault::InvalidConfig)?;
        let index = self.before.saturating_add(self.counts.images);
        let text = self.texts.text(index, fields, before)?.into_owned();
        let (_, after) = history_width(&json!({"type":"text","text":text})).map_err(|_| Fault::InvalidConfig)?;
        self.counts.add(Counts {
            images: 1,
            saved: before.saturating_sub(after),
        });
        Ok(Some(text))
    }

    fn nested(&mut self, content: Option<&mut Value>) -> Result<(), Fault> {
        let Some(items) = content.and_then(Value::as_array_mut) else {
            return Ok(());
        };
        for item in items {
            let kind = item.get("type").and_then(Value::as_str).unwrap_or_default();
            if container(kind) {
                self.nested(item.get_mut("content"))?;
            } else if kind == "image"
                && let Some(fields) = item.as_object()
                && let Some(text) = self.omit(item, fields)?
            {
                *item = json!({"type":"text","text":text});
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        history::image_constants::DEFAULT_IMAGE_RETENTION_PLACEHOLDER,
        run_engine::{Effect, EffectId, ModelStage},
    };

    type Checked<T> = Result<T, Box<dyn std::error::Error>>;

    fn send(rows: &mut Messages, policy: &Requests) -> Checked<Value> {
        let mut messages = rows.clone();
        policy.project(&mut messages)?;
        let mut effects = [Effect::Model {
            id: EffectId(7),
            stage: ModelStage::Standard,
            messages,
        }];
        rows.publish(&mut effects);
        Ok(serde_json::to_value(effects)?)
    }

    #[test]
    fn only_a_dropped_image_sends_the_history_again() -> Checked<()> {
        let image = json!({"type":"image","source":{"kind":"base64","data":"a"}});
        let row = |id| serde_json::from_value(json!({"role":"user","content":[image],"id":id}));
        let window = |latest| Window::new(latest, Placeholder::default());
        let keep = |latest| -> Checked<Requests> {
            Ok(Requests {
                stored: Some(window(latest)?),
                limit: Some((window(latest)?, Arc::default())),
            })
        };
        for (policy, prefix) in [
            (Requests::default(), Some(json!(1))),
            (keep(2)?, Some(json!(1))),
            (keep(1)?, None),
        ] {
            let mut rows = Messages::from(vec![row("a")?]);
            rows.begin_projection(true);
            send(&mut rows, &policy)?;
            rows.push(row("b")?);
            let next = send(&mut rows, &policy)?;
            assert_eq!(next.pointer("/0/prefix"), prefix.as_ref());
            let sent = next.pointer("/0/messages").and_then(Value::as_array).map(Vec::len);
            assert_eq!(sent, Some(if prefix.is_some() { 1 } else { 2 }));
        }
        Ok(())
    }

    fn check_projection(message: &Message, pruned: usize) -> Result<(), serde_json::Error> {
        let blocks = serde_json::to_value(&message.content)?;
        let positions = ["/0/type", "/1/content/0/type", "/1/content/1/content/0/type", "/2/type"];
        for (index, path) in positions.iter().enumerate() {
            let expected = if index < pruned { "text" } else { "image" };
            assert_eq!(blocks.pointer(path).and_then(Value::as_str), Some(expected));
        }
        assert_eq!(
            blocks.pointer("/1/content/1/content/1/text").and_then(Value::as_str),
            Some("caption")
        );
        assert_eq!(message.content.iter().map(images).sum::<usize>(), 4 - pruned);
        Ok(())
    }

    #[test]
    fn retained_suffix_and_totals_across_rounds() -> Checked<()> {
        let image = json!({"type":"image","source":{"kind":"base64","data":"a".repeat(200)}});
        let row: Message = serde_json::from_value(json!({
            "role":"user", "content":[image, {"type":"tool-result", "content":[image,
                {"type":"native-tool-call", "content":[image, {"type":"text","text":"caption"}]}]}, image]
        }))?;
        for keep in 0..=6 {
            let totals = Arc::<Mutex<Counts>>::default();
            let policy = Requests {
                stored: None,
                limit: Some((Window::new(keep, Placeholder::default())?, Arc::clone(&totals))),
            };
            let text = json!({"type":"text","text":DEFAULT_IMAGE_RETENTION_PLACEHOLDER}).to_string();
            for round in 1..=3 {
                let mut messages = Messages::from(vec![Arc::new(row.clone())]);
                policy.project(&mut messages)?;
                let projected = messages.pop().ok_or("one message")?;
                let pruned = 4_usize.saturating_sub(usize::try_from(keep)?);
                check_projection(&projected, pruned)?;
                let counts = totals.lock().map_err(|_| "poisoned")?;
                assert_eq!(counts.images, round * pruned);
                assert_eq!(counts.saved, round * pruned * (image.to_string().len() - text.len()));
            }
        }
        assert!(Window::new(100_001, Placeholder::default()).is_err());
        Ok(())
    }
}
