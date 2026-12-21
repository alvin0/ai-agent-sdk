use crate::{
    io::bridge::policy::{Effect, Fault},
    js_json_utf16::truncate,
    js_text::is_js_whitespace,
};
use serde_json::{Map, Value, json};
use std::borrow::Cow;

pub(crate) const PREVIEW_MESSAGES: u64 = 8;

pub fn summary(input: &Value, host: &mut Effect<'_>) -> Result<Value, Fault> {
    let count = input.as_u64().unwrap_or_default();
    let mut out = Map::new();
    out.insert("messageCount".into(), json!(count));
    copy(&mut out, "lastMessageId", host("last", Value::Null)?);
    if let Some(system) = host("system", Value::Null)?.as_str() {
        out.insert("system".into(), json!(clip(system)));
    }
    copy(&mut out, "tools", host("tools", Value::Null)?);
    let dropped = count.saturating_sub(PREVIEW_MESSAGES);
    if dropped != 0 {
        out.insert("earlierMessagesOmitted".into(), json!(dropped));
    }
    let mut messages = Vec::new();
    for index in dropped..count {
        messages.push(preview(&host("message", json!(index))?));
    }
    out.insert("messages".into(), Value::Array(messages));
    Ok(Value::Object(out))
}

fn copy(out: &mut Map<String, Value>, field: &str, value: Value) {
    if !value.is_null() {
        out.insert(field.into(), value);
    }
}

fn preview(input: &Value) -> Value {
    let blocks = input.get("blocks").and_then(Value::as_array).into_iter().flatten();
    let mut out = Map::new();
    for field in ["role", "producer"] {
        if let Some(value) = input.get(field) {
            out.insert(field.into(), value.clone());
        }
    }
    append_content_preview(
        &mut out,
        blocks.map(|block| {
            let text = |field| block.get(field).and_then(Value::as_str);
            match text("type").unwrap_or("undefined") {
                "text" | "reasoning" | "tool-result" => PreviewPart::Text(text("text").unwrap_or_default().into()),
                "tool-call" => PreviewPart::Call {
                    name: text("name").unwrap_or("undefined"),
                    arguments: text("arguments").unwrap_or_default(),
                },
                kind => PreviewPart::Other(kind),
            }
        }),
    );
    Value::Object(out)
}

pub(crate) enum PreviewPart<'a> {
    Text(Cow<'a, str>),
    Call { name: &'a str, arguments: &'a str },
    Other(&'a str),
}

pub(crate) fn append_content_preview<'a>(out: &mut Map<String, Value>, blocks: impl Iterator<Item = PreviewPart<'a>>) {
    let (text, calls) = content_preview(blocks);
    if let Some(text) = text {
        out.insert("text".into(), Value::String(text));
    }
    if !calls.is_empty() {
        out.insert("toolCalls".into(), json!(calls));
    }
}

pub(crate) fn content_preview<'a>(blocks: impl Iterator<Item = PreviewPart<'a>>) -> (Option<String>, Vec<String>) {
    let mut parts = Vec::new();
    let mut calls = Vec::new();
    for block in blocks {
        match block {
            PreviewPart::Text(text) => parts.push(text),
            PreviewPart::Call { name, arguments } => calls.push(format!("{name}({})", clip(arguments))),
            PreviewPart::Other(kind) => parts.push(format!("[{kind}]").into()),
        }
    }
    let text = (!parts.is_empty()).then(|| {
        let joined = parts
            .iter()
            .enumerate()
            .flat_map(|(index, text)| (index != 0).then_some(' ').into_iter().chain(text.chars()));
        clip_chars(joined)
    });
    (text, calls)
}

pub(crate) fn clip(input: &str) -> String {
    clip_chars(input.chars())
}

fn clip_chars(chars: impl Iterator<Item = char>) -> String {
    let mut flat = String::new();
    let mut space = false;
    let mut units = 0;
    let mut marker = false;
    for c in chars {
        if u16::try_from(u32::from(c)).is_ok_and(is_js_whitespace) {
            space = !flat.is_empty();
            continue;
        }
        if space {
            append(' ', &mut flat, &mut units, &mut marker);
            space = false;
        }
        append(c, &mut flat, &mut units, &mut marker);
        if units > 600 {
            let mut prefix = truncate(&flat, 600);
            prefix.push('…');
            return prefix;
        }
    }
    flat
}

fn append(c: char, flat: &mut String, units: &mut usize, marker: &mut bool) {
    flat.push(c);
    if *marker {
        *marker = false;
    } else {
        *marker = c == crate::js_json_utf16::MARKER;
        *units += c.len_utf16();
    }
}

#[cfg(test)]
mod tests {
    use super::clip;
    use crate::{
        js_json_utf16::{from_units, text_size, truncate},
        js_text::is_js_whitespace,
    };

    fn old_clip(input: &str) -> String {
        let mut flat = String::new();
        let mut space = false;
        for c in input.chars() {
            if u16::try_from(u32::from(c)).is_ok_and(is_js_whitespace) {
                space = !flat.is_empty();
                continue;
            }
            if space {
                flat.push(' ');
                space = false;
            }
            flat.push(c);
        }
        if text_size(&flat).0 > 600 {
            flat = truncate(&flat, 600);
            flat.push('…');
        }
        flat
    }

    #[test]
    fn bounded_preview_matches_legacy_utf16_clipping() {
        let tokens = ["a", "🧪", "\r\n", "\u{a0}", "\u{feff}", "\u{2028}", "\u{2029}"];
        let escaped = from_units([0xd801, 0xe000, 0xdc39]);
        for length in 580..=620 {
            for token in tokens.iter().copied().chain([escaped.as_str()]) {
                let input = format!("  {}{token}{escaped}{token}x\t ", "a".repeat(length));
                assert_eq!(clip(&input), old_clip(&input));
            }
        }
    }
}
