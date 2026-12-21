use super::super::join_text;
use crate::model::ContentBlock;
use serde_json::Value;

pub(super) fn joined_blocks(blocks: &[ContentBlock]) -> String {
    join_parts(
        blocks
            .iter()
            .filter(|block| block.kind == "text")
            .map(|block| block.fields.get("text")),
    )
}

pub(super) fn join_parts<'a>(texts: impl Iterator<Item = Option<&'a Value>>) -> String {
    let mut joined = String::new();
    for (index, text) in texts.enumerate() {
        if index != 0 {
            joined.push('\n');
        }
        match text {
            Some(Value::String(text)) => joined.push_str(text),
            Some(value) => joined.push_str(&join_text(value)),
            None => {}
        }
    }
    joined
}

// Most requests carry one text block per message. Borrow it without joining.
pub(super) fn join_projected<'a>(mut texts: impl Iterator<Item = Option<&'a Value>>) -> std::borrow::Cow<'a, str> {
    use std::borrow::Cow;
    let Some(first) = texts.next() else {
        return Cow::Borrowed("");
    };
    match texts.next() {
        None => match first {
            Some(Value::String(text)) => Cow::Borrowed(text),
            Some(value) => Cow::Owned(join_text(value)),
            None => Cow::Borrowed(""),
        },
        Some(second) => Cow::Owned(join_parts([first, second].into_iter().chain(texts))),
    }
}

pub(super) fn system<'a>(options: &super::GenerateOptions, entries: impl Iterator<Item = super::View<'a>>) -> String {
    options
        .system
        .iter()
        .map(join_text)
        .chain(
            entries
                .filter_map(|entry| match entry {
                    super::View::Blocks(message) if message.role == "system" => Some(joined_blocks(&message.content)),
                    _ => None,
                })
                .filter(|text| !text.is_empty()),
        )
        .collect::<Vec<_>>()
        .join("\n\n")
}

#[cfg(test)]
mod tests {
    use super::{Value, join_parts, join_text};
    use serde_json::json;

    #[test]
    fn joins_borrowed_text_with_the_same_empty_slots_and_coercions() {
        let values = [
            None,
            Some(Value::Null),
            Some(json!("é🧪")),
            Some(json!(42)),
            Some(json!(["a", null])),
        ];
        for first in &values {
            for second in &values {
                let pieces = [first.as_ref(), second.as_ref()];
                let expected = pieces.map(|piece| piece.map_or_else(String::new, join_text)).join("\n");
                assert_eq!(join_parts(pieces.into_iter()), expected);
            }
        }
    }
}
