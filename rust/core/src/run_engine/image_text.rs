//! The text that stands for an omitted image. An application may supply it by
//! a callback, which runs once for each image.
use super::{
    Fault,
    wire::{WireFault, encode},
};
use crate::{
    history::image_constants::{DEFAULT_IMAGE_RETENTION_PLACEHOLDER, MAX_IMAGE_RETENTION_PLACEHOLDER_CHARS},
    model::Message,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    borrow::Cow,
    cell::{Cell, RefCell},
    collections::HashMap,
    mem::ManuallyDrop,
    rc::Rc,
    sync::{Arc, Mutex, MutexGuard, Weak},
};

type Render = Rc<dyn Fn(&str) -> Option<String>>;

thread_local! {
    // A callback holds host references. The host can be gone when its thread
    // ends, so only the owner of a callback releases it.
    static RENDERERS: RefCell<ManuallyDrop<HashMap<u32, Render>>> = RefCell::default();
    static NEXT: Cell<u32> = const { Cell::new(0) };
    static OFFERED: Cell<Option<u32>> = const { Cell::new(None) };
    static RENDERING: Cell<bool> = const { Cell::new(false) };
}

/// Keep a callback until the engine that gets its number is gone. An engine
/// takes it at once. A callback that no engine took goes with the next one.
pub fn register(render: impl Fn(&str) -> Option<String> + 'static) -> u32 {
    let id = NEXT.get().wrapping_add(1);
    NEXT.set(id);
    if let Some(left) = OFFERED.replace(Some(id)) {
        release(left);
    }
    RENDERERS.with(|all| all.borrow_mut().insert(id, Rc::new(render)));
    id
}

fn release(id: u32) {
    let released = RENDERERS.try_with(|all| all.borrow_mut().remove(&id));
    drop(released);
}

/// Refuse to enter an engine from a callback. The engine that called it is in use.
pub fn idle() -> Result<(), WireFault> {
    if RENDERING.get() {
        return Err(WireFault::Run(Fault::HostFailure));
    }
    Ok(())
}

fn render(id: u32, info: &str) -> Option<String> {
    let render = RENDERERS.with(|all| all.borrow().get(&id).cloned())?;
    let outer = RENDERING.replace(true);
    let text = render(info);
    RENDERING.set(outer);
    text
}

/// The texts of the images of a message, in order.
struct Written {
    /// While this lives, no other message gets the same address.
    message: Weak<Message>,
    /// The images that the message lost before.
    lost: usize,
    texts: List,
}

enum Renderer {
    Slot(u32),
    Native(super::retention::Factory),
}

struct Custom {
    renderer: Renderer,
    messages: Mutex<HashMap<usize, Written>>,
}

impl Drop for Custom {
    fn drop(&mut self) {
        if let Renderer::Slot(id) = self.renderer {
            release(id);
        }
    }
}

#[derive(Clone, Default, Deserialize)]
#[serde(from = "u32")]
pub(super) struct Placeholder(Option<Arc<Custom>>);

impl From<u32> for Placeholder {
    fn from(id: u32) -> Self {
        if OFFERED.get() == Some(id) {
            OFFERED.set(None);
        }
        Self(Some(Arc::new(Custom {
            renderer: Renderer::Slot(id),
            messages: Mutex::default(),
        })))
    }
}

/// What a callback learns about an image. It does not get the image data.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Info {
    source_kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    media_type: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    detail: Option<Value>,
    serialized_bytes: usize,
}

impl From<Info> for super::retention::ImageRetentionInfo {
    fn from(info: Info) -> Self {
        let string = |value: Value| value.as_str().map(str::to_owned);
        Self {
            source_kind: info.source_kind,
            media_type: info.media_type.and_then(string),
            detail: info.detail.and_then(string),
            serialized_bytes: info.serialized_bytes,
        }
    }
}

impl Placeholder {
    pub(super) fn factory(&self) -> Option<super::retention::Factory> {
        match &self.0.as_ref()?.renderer {
            Renderer::Native(factory) => Some(factory.clone()),
            Renderer::Slot(_) => None,
        }
    }

    pub(super) fn native(render: super::retention::Factory) -> Self {
        Self(Some(Arc::new(Custom {
            renderer: Renderer::Native(render),
            messages: Mutex::default(),
        })))
    }

    /// The texts for the images of one message.
    pub(super) fn of(&self, message: &Arc<Message>) -> Result<Texts, Fault> {
        let written = self.0.as_ref().map(|custom| {
            let mut messages = custom.messages()?;
            let written = messages.entry(address(message)).or_insert_with(|| Written {
                message: Arc::downgrade(message),
                lost: 0,
                texts: Arc::default(),
            });
            Ok((Arc::clone(custom), written.lost, Arc::clone(&written.texts)))
        });
        written.transpose().map(Texts)
    }
}

fn address(message: &Arc<Message>) -> usize {
    Arc::as_ptr(message).addr()
}

type List = Arc<Mutex<Vec<Arc<str>>>>;

pub(super) struct Texts(Option<(Arc<Custom>, usize, List)>);

impl Texts {
    /// The text for the image at `index`. An image gets its text after the
    /// images before it, and it keeps that text.
    pub(super) fn text(
        &self,
        index: usize,
        fields: &crate::model::ExtraFields,
        bytes: usize,
    ) -> Result<Cow<'static, str>, Fault> {
        let Some((custom, lost, texts)) = &self.0 else {
            return Ok(DEFAULT_IMAGE_RETENTION_PLACEHOLDER.into());
        };
        let index = lost.saturating_add(index);
        let mut texts = texts.lock().map_err(|_| Fault::CompletionOrder)?;
        if texts.len() <= index {
            texts.push(custom.write(fields, bytes)?);
        }
        let text = texts.get(index).ok_or(Fault::CompletionOrder)?;
        Ok(text.to_string().into())
    }

    /// `message` takes the place of the one with these texts. It has no more
    /// than the images after the first `lost`, and they keep their texts.
    pub(super) fn follow(&self, message: &Arc<Message>, lost: usize) -> Result<(), Fault> {
        if let Some((custom, before, texts)) = &self.0 {
            let written = Written {
                message: Arc::downgrade(message),
                lost: before.saturating_add(lost),
                texts: Arc::clone(texts),
            };
            custom.messages()?.insert(address(message), written);
        }
        Ok(())
    }
}

impl Custom {
    /// The messages with a text. A full table loses those that are gone.
    fn messages(&self) -> Result<MutexGuard<'_, HashMap<usize, Written>>, Fault> {
        let mut messages = self.messages.lock().map_err(|_| Fault::CompletionOrder)?;
        if messages.len() == messages.capacity() {
            messages.retain(|_, written| written.message.strong_count() > 0);
        }
        Ok(messages)
    }

    fn write(&self, fields: &crate::model::ExtraFields, bytes: usize) -> Result<Arc<str>, Fault> {
        let source = fields.get("source").ok_or(Fault::InvalidConfig)?;
        let kind = source.get("kind").and_then(Value::as_str).ok_or(Fault::InvalidConfig)?;
        let info = Info {
            media_type: source
                .get("mediaType")
                .filter(|v| kind == "base64" && !v.is_null())
                .cloned(),
            source_kind: kind.to_owned(),
            detail: fields.get("detail").filter(|v| v.is_string()).cloned(),
            serialized_bytes: bytes,
        };
        let answer = match &self.renderer {
            Renderer::Slot(id) => render(*id, &encode(&info).map_err(|_| Fault::InvalidConfig)?),
            Renderer::Native(factory) => factory(&info.into()),
        };
        Ok(answer.map_or_else(
            || DEFAULT_IMAGE_RETENTION_PLACEHOLDER.into(),
            |text| bounded(&text).into(),
        ))
    }
}

fn bounded(text: &str) -> &str {
    let mut units = 0;
    let end = text.char_indices().find(|(_, letter)| {
        units += letter.len_utf16();
        units > MAX_IMAGE_RETENTION_PLACEHOLDER_CHARS
    });
    end.and_then(|(index, _)| text.get(..index)).unwrap_or(text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn message() -> Result<Message, Fault> {
        serde_json::from_value(json!({"role":"user","content":[]})).map_err(|_| Fault::InvalidConfig)
    }

    #[test]
    fn each_image_is_rendered_once_until_the_owner_is_gone() -> Result<(), Fault> {
        let seen = Rc::new(RefCell::new(Vec::new()));
        let log = Rc::clone(&seen);
        let id = register(move |info| {
            log.borrow_mut().push((info.to_owned(), idle().is_err()));
            Some("x".repeat(600))
        });
        let image =
            json!({"type":"image","source":{"kind":"base64","mediaType":"image/png","data":"AA"},"detail":"low"});
        let placeholder = Placeholder::from(id);
        let message = Arc::new(message()?);
        for index in [0, 1, 0, 1] {
            assert_eq!(
                placeholder
                    .of(&message)?
                    .text(index, image.as_object().ok_or(Fault::InvalidConfig)?, 90)?
                    .len(),
                MAX_IMAGE_RETENTION_PLACEHOLDER_CHARS
            );
        }
        let info = r#"{"sourceKind":"base64","mediaType":"image/png","detail":"low","serializedBytes":90}"#;
        assert_eq!(*seen.borrow(), [(info.to_owned(), true), (info.to_owned(), true)]);
        assert!(idle().is_ok());
        assert_eq!(Rc::strong_count(&seen), 2);
        drop(placeholder);
        assert_eq!(Rc::strong_count(&seen), 1);
        Ok(())
    }

    #[test]
    fn a_missing_or_failed_callback_gives_the_default() -> Result<(), Fault> {
        let image = json!({"type":"image","source":{"kind":"url","url":"https://a.test/b"}});
        for placeholder in [
            Placeholder::default(),
            Placeholder::from(u32::MAX),
            Placeholder::from(register(|_| None)),
        ] {
            let texts = placeholder.of(&Arc::new(message()?))?;
            assert_eq!(
                texts.text(0, image.as_object().ok_or(Fault::InvalidConfig)?, 60)?,
                DEFAULT_IMAGE_RETENTION_PLACEHOLDER
            );
        }
        Ok(())
    }

    #[test]
    fn a_callback_that_no_engine_took_goes_with_the_next_one() {
        let held = Rc::new(());
        let offer = || {
            let held = Rc::clone(&held);
            register(move |_| Some(format!("{held:?}")))
        };
        let taken = Placeholder::from(offer());
        offer();
        offer();
        assert_eq!(Rc::strong_count(&held), 3);
        drop(taken);
        assert_eq!(Rc::strong_count(&held), 2);
    }
}
