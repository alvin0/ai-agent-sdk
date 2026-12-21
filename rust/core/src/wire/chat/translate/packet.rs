//! Directly encode continued text and reasoning into the outgoing packet.
//! Only accept unescaped borrowed text. All other cases go through the
//! same general frame processor used by the portable Translator API.
use super::{Translation, Translator, trim_js};
use crate::js_json::write_string;
use serde::{
    Deserialize, Deserializer,
    de::{MapAccess, Visitor, value::MapAccessDeserializer},
};
use std::marker::PhantomData;

// Serde's default struct visitor also accepts positional arrays. A provider
// choice and its delta must be objects before we may borrow the string.
struct Object<T>(T);

impl<'de, T: Deserialize<'de>> Deserialize<'de> for Object<T> {
    fn deserialize<D: Deserializer<'de>>(decoder: D) -> Result<Self, D::Error> {
        struct Fields<T>(PhantomData<T>);
        impl<'de, T: Deserialize<'de>> Visitor<'de> for Fields<T> {
            type Value = Object<T>;

            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("a JSON object")
            }

            fn visit_map<M: MapAccess<'de>>(self, map: M) -> Result<Self::Value, M::Error> {
                T::deserialize(MapAccessDeserializer::new(map)).map(Object)
            }
        }
        decoder.deserialize_map(Fields(PhantomData))
    }
}

#[derive(Deserialize)]
struct Frame<'a> {
    #[serde(borrow)]
    choices: [Object<Choice<'a>>; 1],
    #[serde(rename = "usage")]
    _usage: Option<()>,
    #[serde(rename = "error")]
    _error: Option<()>,
}

#[derive(Deserialize)]
struct Choice<'a> {
    index: u32,
    #[serde(borrow)]
    delta: Object<Delta<'a>>,
    #[serde(rename = "finish_reason")]
    _finish: Option<()>,
}

#[derive(Deserialize)]
struct Delta<'a> {
    #[serde(borrow)]
    content: Option<&'a str>,
    #[serde(borrow)]
    reasoning_content: Option<&'a str>,
    #[serde(borrow)]
    reasoning: Option<&'a str>,
    #[serde(rename = "tool_calls")]
    _calls: Option<()>,
    #[serde(rename = "refusal")]
    _refusal: Option<()>,
}

impl Translator {
    pub(in crate::wire::chat) fn encoded(&mut self, frames: impl IntoIterator<Item = impl AsRef<str>>) -> String {
        let mut output = String::from(r#"{"value":{"chunks":["#);
        let mut result = Translation::default();
        for frame in frames {
            let data = trim_js(frame.as_ref());
            if self.append_text(data, &mut output) {
                continue;
            }
            self.push_frame(data, &mut result);
            for chunk in result.chunks.drain(..) {
                output.push_str(&super::super::stringify(&chunk));
                output.push(',');
            }
            if result.error.is_some() {
                break;
            }
        }
        if output.ends_with(',') {
            output.pop();
        }
        output.push(']');
        if let Some(error) = result.error {
            output.push_str(r#","error":"#);
            output.push_str(&super::super::stringify(&serde_json::json!(error)));
        }
        if let Some(input) = result.syntax_input {
            output.push_str(r#","syntaxInput":"#);
            output.push_str(&super::super::stringify(&serde_json::Value::String(input)));
        }
        output.push_str("}}");
        output
    }

    fn append_text(&mut self, data: &str, output: &mut String) -> bool {
        if (self.text.is_none() && self.reasoning.is_none())
            || !data.starts_with('{')
            || data.contains(crate::js_json_utf16::MARKER)
        {
            return false;
        }
        let Ok(frame) = serde_json::from_str::<Frame<'_>>(data) else {
            return false;
        };
        let [Object(choice)] = frame.choices;
        let delta = choice.delta.0;
        let (text, block, reasoning) = match (delta.content, delta.reasoning_content, delta.reasoning) {
            (Some(text), None, None)
                if self
                    .think
                    .as_ref()
                    .is_none_or(super::super::think::Splitter::releases_text) =>
            {
                (text, &mut self.text, false)
            }
            (None, Some(text), None) | (None, None, Some(text)) => (text, &mut self.reasoning, true),
            _ => return false,
        };
        let Some(block) = block else { return false };
        if text.is_empty() {
            return false;
        }
        if !self.policy.follow_choice(f64::from(choice.index)) {
            return true;
        }
        block.content.push_str(text);
        output.push_str(if reasoning {
            r#"{"type":"reasoning-delta","index":"#
        } else {
            r#"{"type":"text-delta","index":"#
        });
        output.push_str(ryu_js::Buffer::new().format(block.index));
        output.push_str(r#","text":"#);
        write_string(text, output);
        output.push_str(if reasoning { r#","kind":"content"},"# } else { "}," });
        true
    }
}
