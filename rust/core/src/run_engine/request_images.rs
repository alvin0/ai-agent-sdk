//! Project the request copy in reverse chronological order. The journal retains
//! the original bytes and a session shares only cumulative counts with its runs.
use super::{
    Fault,
    history_log::HistoryLog,
    wire::{WireFault, encode, history_width},
};
use crate::{
    history::image_constants::{DEFAULT_IMAGE_RETENTION_PLACEHOLDER, MAX_IMAGE_RETENTION_KEEP_LATEST},
    model::{ContentBlock, Message},
};
use serde::Serialize;
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};

#[derive(Default)]
pub(super) struct Counts {
    pub(super) images: usize,
    pub(super) saved: usize,
}

#[derive(Clone)]
pub(super) struct Retention {
    latest: u32,
    totals: Arc<Mutex<Counts>>,
}

impl Retention {
    pub(super) fn capture(limit: Option<u32>) -> Result<Option<Self>, WireFault> {
        limit.map(Self::new).transpose().map_err(WireFault::Run)
    }

    fn new(latest: u32) -> Result<Self, Fault> {
        if f64::from(latest) > MAX_IMAGE_RETENTION_KEEP_LATEST {
            return Err(Fault::InvalidConfig);
        }
        Ok(Self {
            latest,
            totals: Arc::default(),
        })
    }

    pub(super) fn project(&self, messages: &mut [Arc<Message>]) -> Result<(), Fault> {
        let counts = project_images(messages, self.latest)?;
        let mut totals = self.totals.lock().map_err(|_| Fault::CompletionOrder)?;
        totals.images = totals.images.saturating_add(counts.images);
        totals.saved = totals.saved.saturating_add(counts.saved);
        Ok(())
    }

    pub(super) fn snapshot(&self, log: &HistoryLog) -> Result<String, WireFault> {
        let retained: usize = log
            .snapshot()
            .after(0)
            .unwrap_or_default()
            .iter()
            .map(|row| image_count(&row.event))
            .sum();
        let totals = self.totals.lock().map_err(|_| WireFault::Run(Fault::CompletionOrder))?;
        let (persist, pruned, saved) = log.persisted_images();
        encode(&json!({
            "keepLatest": self.latest, "persist": persist, "imagesRetained": retained,
            "imagesPruned": totals.images, "bytesSaved": totals.saved,
            "requestImagesPruned": totals.images, "requestBytesSaved": totals.saved,
            "persistedImagesPruned": pruned, "persistedBytesSaved": saved,
        }))
    }
}

/// Only a row that loses an image gets its own copy.
pub(super) fn project_images(messages: &mut [Arc<Message>], latest: u32) -> Result<Counts, Fault> {
    let mut totals = Counts::default();
    let mut keep = latest;
    for message in messages.iter_mut().rev() {
        let held =
            u32::try_from(message.content.iter().map(images).sum::<usize>()).map_err(|_| Fault::InvalidConfig)?;
        if held > keep {
            let counts = project_blocks(Arc::make_mut(message).content.iter_mut().rev(), keep)?;
            totals.images = totals.images.saturating_add(counts.images);
            totals.saved = totals.saved.saturating_add(counts.saved);
        }
        keep = keep.saturating_sub(held);
    }
    Ok(totals)
}

pub(super) fn project_blocks<'a>(
    blocks: impl Iterator<Item = &'a mut ContentBlock>,
    latest: u32,
) -> Result<Counts, Fault> {
    let mut projection = Projection {
        keep: latest,
        counts: Counts::default(),
    };
    for block in blocks {
        match block.kind.as_str() {
            "image" if projection.omit(block)? => {
                block.kind = "text".into();
                block.fields.clear();
                block
                    .fields
                    .insert("text".into(), DEFAULT_IMAGE_RETENTION_PLACEHOLDER.into());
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

struct Projection {
    keep: u32,
    counts: Counts,
}

fn placeholder() -> Value {
    json!({"type":"text","text":DEFAULT_IMAGE_RETENTION_PLACEHOLDER})
}

impl Projection {
    fn omit(&mut self, image: &impl Serialize) -> Result<bool, Fault> {
        if self.keep > 0 {
            self.keep -= 1;
            return Ok(false);
        }
        let (_, before) = history_width(image).map_err(|_| Fault::InvalidConfig)?;
        let (_, after) = history_width(&placeholder()).map_err(|_| Fault::InvalidConfig)?;
        self.counts.images += 1;
        self.counts.saved = self.counts.saved.saturating_add(before.saturating_sub(after));
        Ok(true)
    }

    fn nested(&mut self, content: Option<&mut Value>) -> Result<(), Fault> {
        let Some(items) = content.and_then(Value::as_array_mut) else {
            return Ok(());
        };
        for item in items.iter_mut().rev() {
            match item.get("type").and_then(Value::as_str) {
                Some("image") if self.omit(item)? => *item = placeholder(),
                Some(kind) if container(kind) => self.nested(item.get_mut("content"))?,
                _ => {}
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn retained_suffix_and_totals_across_rounds() -> Result<(), Box<dyn std::error::Error>> {
        let image = json!({"type":"image","source":{"kind":"base64","data":"a".repeat(200)}});
        let row: Message = serde_json::from_value(json!({
            "role":"user", "content":[image, {"type":"tool-result", "content":[image,
                {"type":"native-tool-call", "content":[image, {"type":"text","text":"caption"}]}]}, image]
        }))?;
        for keep in 0..=6 {
            let policy = Retention::new(keep)?;
            for round in 1..=3 {
                let mut messages = [Arc::new(row.clone())];
                policy.project(&mut messages)?;
                let [projected] = messages;
                let pruned = 4_usize.saturating_sub(usize::try_from(keep)?);
                check_projection(&projected, pruned)?;
                let counts = policy.totals.lock().map_err(|_| "poisoned")?;
                assert_eq!(counts.images, round * pruned);
                assert_eq!(
                    counts.saved,
                    round * pruned * (image.to_string().len() - placeholder().to_string().len())
                );
            }
        }
        assert!(Retention::new(100_001).is_err());
        Ok(())
    }
}
