//! Find the context sections that a history already holds.
use super::{CONTEXT_SECTION_PRODUCER_PREFIX, Node};
use crate::model::Message;
use std::{collections::BTreeMap, sync::Arc};

pub(super) fn section_message(message: &Message) -> Option<(&str, &str, &str)> {
    let source = message.extra.get("source")?;
    if source.get("kind")?.as_str()? != "app" {
        return None;
    }
    let name = source
        .get("producer")?
        .as_str()?
        .strip_prefix(CONTEXT_SECTION_PRODUCER_PREFIX)?;
    let id = message.extra.get("id")?.as_str()?;
    let [block] = message.content.as_slice() else {
        return None;
    };
    if block.kind != "text" {
        return None;
    }
    Some((name, id, block.fields.get("text")?.as_str()?))
}

pub(super) fn scan(history: &[Arc<Message>]) -> BTreeMap<String, Node> {
    history
        .iter()
        .filter_map(|message| {
            let (name, id, text) = section_message(message)?;
            Some((
                name.to_owned(),
                Node {
                    id: id.into(),
                    text: text.into(),
                    revision: None,
                    retracted: false,
                },
            ))
        })
        .collect()
}
