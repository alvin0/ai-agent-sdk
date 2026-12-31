//! Select and project media in content, including nested tool and provider results.
use super::{omitted, source_detail};
use crate::model::{ContentBlock, ExtraFields, Message};
use serde_json::{Value, json};
use std::borrow::Cow;

#[derive(Clone, Copy)]
pub(crate) enum Media {
    Image,
    Document,
}

impl Media {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Image => "image",
            Self::Document => "document",
        }
    }

    pub(crate) fn filename(self) -> bool {
        matches!(self, Self::Document)
    }

    pub(crate) fn text(self, filename: Option<&str>, detail: Option<&str>) -> String {
        let name = filename.filter(|_| self.filename());
        omitted(self.name(), name.or(detail))
    }

    fn placeholder(self, fields: &ExtraFields) -> String {
        let source = fields.get("source");
        let kind = source.and_then(|item| item.get("kind")?.as_str());
        let Ok(key) = source_detail(|name| Ok::<_, std::convert::Infallible>(kind == Some(name)));
        let detail = source.and_then(|item| item.get(key)?.as_str());
        self.text(fields.get("filename").and_then(Value::as_str), detail)
    }
}

pub(crate) enum Action {
    Retain,
    Enter,
    Replace(Media),
}

/// Ask for each tag lazily. An accessor in a live message can observe each comparison.
pub(crate) fn classify<E>(selection: Selection, mut is: impl FnMut(&str) -> Result<bool, E>) -> Result<Action, E> {
    if selection.image && is("image")? {
        Ok(Action::Replace(Media::Image))
    } else if selection.document && is("document")? {
        Ok(Action::Replace(Media::Document))
    } else if is("tool-result")? || is("native-tool-call")? {
        Ok(Action::Enter)
    } else {
        Ok(Action::Retain)
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Selection {
    image: bool,
    document: bool,
}

impl From<Media> for Selection {
    fn from(media: Media) -> Self {
        match media {
            Media::Image => Self::new(true, false),
            Media::Document => Self::new(false, true),
        }
    }
}

impl Selection {
    pub(crate) const fn new(image: bool, document: bool) -> Self {
        Self { image, document }
    }

    pub(crate) fn action(self, kind: &str) -> Action {
        let Ok(action) = classify(self, |key| Ok::<_, std::convert::Infallible>(kind == key));
        action
    }

    pub(crate) fn contains(self, content: &[ContentBlock]) -> bool {
        content.iter().any(|block| self.found(&block.kind, &block.fields))
    }

    fn found(self, kind: &str, fields: &ExtraFields) -> bool {
        match self.action(kind) {
            Action::Replace(_) => true,
            Action::Retain => false,
            Action::Enter => children(fields).any(|(kind, fields)| self.found(kind, fields)),
        }
    }

    pub(crate) fn project(self, content: &mut [ContentBlock]) {
        for block in content {
            match self.action(&block.kind) {
                Action::Replace(medium) => {
                    let text = medium.placeholder(&block.fields);
                    block.kind = "text".into();
                    block.fields.clear();
                    block.fields.insert("text".into(), Value::String(text));
                }
                Action::Enter => self.nested(&mut block.fields),
                Action::Retain => {}
            }
        }
    }

    fn nested(self, fields: &mut ExtraFields) {
        let Some(content) = fields.get_mut("content").and_then(Value::as_array_mut) else {
            return;
        };
        for value in content {
            let Some(fields) = value.as_object_mut() else { continue };
            match self.action(kind(fields)) {
                Action::Replace(medium) => *value = json!({"type":"text","text":medium.placeholder(fields)}),
                Action::Enter => self.nested(fields),
                Action::Retain => {}
            }
        }
    }

    pub(crate) fn projected(self, messages: &[Message]) -> Cow<'_, [Message]> {
        let Some(index) = messages.iter().position(|row| self.contains(&row.content)) else {
            return Cow::Borrowed(messages);
        };
        let mut rows = messages.to_owned();
        for row in rows.iter_mut().skip(index) {
            self.project(&mut row.content);
        }
        Cow::Owned(rows)
    }
}

fn kind(fields: &ExtraFields) -> &str {
    fields.get("type").and_then(Value::as_str).unwrap_or_default()
}

fn children(fields: &ExtraFields) -> impl Iterator<Item = (&str, &ExtraFields)> {
    fields
        .get("content")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_object)
        .map(|fields| (kind(fields), fields))
}

/// One traversal serves both the retention count and the request's modality cache.
#[derive(Default)]
pub(crate) struct Inventory {
    pub(crate) images: usize,
    pub(crate) documents: bool,
}

impl Inventory {
    pub(crate) fn include(&mut self, block: &ContentBlock) {
        self.scan(&block.kind, &block.fields);
    }

    fn scan(&mut self, kind: &str, fields: &ExtraFields) {
        match Selection::new(true, true).action(kind) {
            Action::Replace(Media::Image) => self.images = self.images.saturating_add(1),
            Action::Replace(Media::Document) => self.documents = true,
            Action::Enter => {
                for (kind, fields) in children(fields) {
                    self.scan(kind, fields);
                }
            }
            Action::Retain => {}
        }
    }
}
