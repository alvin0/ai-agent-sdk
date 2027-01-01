use crate::js_json_utf16 as utf16;
use crate::wire::codec::stringify_decision;
use serde_json::Value;

/// JavaScript input can contain UTF-16 code units without a Unicode scalar.
/// Within a bridge task, the existing wire codec gives those units a reversible representation.
#[derive(Clone, Copy, Default)]
pub(super) enum TextMode {
    #[default]
    Unicode,
    Utf16,
}

impl TextMode {
    pub(super) fn reply(self, text: &str) -> serde_json::Result<Value> {
        let reader = crate::service_reply::Reply::Decision;
        match self {
            Self::Unicode => reader.read(text),
            Self::Utf16 => reader.host(text),
        }
    }

    pub(super) fn parse(self, text: &str) -> serde_json::Result<Value> {
        match self {
            Self::Unicode => serde_json::from_str(text),
            Self::Utf16 => serde_json::from_str(&utf16::encode(text)),
        }
    }

    pub(super) fn restore(self, text: String, join_surrogates: bool) -> String {
        match self {
            Self::Unicode => text,
            Self::Utf16 => utf16::decode_with(text, join_surrogates),
        }
    }

    pub(super) fn stringify(self, value: &Value) -> String {
        self.restore(stringify_decision(value), false)
    }

    /// Embed a fully serialized JSON document in an opaque string value.
    pub(super) fn pack(self, text: String) -> String {
        match self {
            Self::Unicode => text,
            Self::Utf16 => utf16::protect_marker(&text),
        }
    }

    pub(super) fn lengths(self, text: &str) -> (usize, usize) {
        match self {
            Self::Unicode => (text.encode_utf16().count(), text.len()),
            Self::Utf16 => utf16::text_size(text),
        }
    }
}
