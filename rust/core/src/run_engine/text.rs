//! A projection into a finalized immutable message. A joined or rewritten
//! answer owns its own string. Neither representation changes the wire type.
use crate::model::Message;
use std::{ops::Deref, sync::Arc};

pub(super) const LARGE: usize = 64 * 1024;

#[derive(Debug, Clone)]
pub enum Text {
    Owned(String),
    Block(Arc<Message>, usize),
}

impl Text {
    pub(super) fn block(message: &Arc<Message>, index: usize) -> Self {
        Self::Block(message.clone(), index)
    }
}

impl Default for Text {
    fn default() -> Self {
        Self::Owned(String::new())
    }
}

impl From<String> for Text {
    fn from(text: String) -> Self {
        Self::Owned(text)
    }
}

impl Deref for Text {
    type Target = str;
    fn deref(&self) -> &str {
        match self {
            Self::Owned(value) => value,
            Self::Block(message, index) => message
                .content
                .get(*index)
                .and_then(|block| block.fields.get("text")?.as_str())
                .unwrap_or_default(),
        }
    }
}

impl serde::Serialize for Text {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self)
    }
}
