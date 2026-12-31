//! The call that a program makes to one child tool.
use crate::run_engine::program::retained::Definition;
use serde::{Deserialize, Deserializer};
use serde_json::value::RawValue;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(in crate::run_engine::program) struct Call<'a> {
    pub(super) name: String,
    pub(super) generation: Option<Definition>,
    pub(super) authority_error: Option<u32>,
    #[serde(borrow)]
    pub(super) arguments: Arguments<'a>,
    #[serde(default)]
    pub(super) plain_arguments: bool,
    #[serde(default)]
    pub(super) retain: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(in crate::run_engine::program) struct Arguments<'a> {
    kind: ArgumentKind,
    #[serde(default)]
    facts: u32,
    #[serde(borrow, default, deserialize_with = "present")]
    value: Option<&'a RawValue>,
}

/// A program can pass `null`. That is a value, not a missing argument.
fn present<'de, D: Deserializer<'de>>(decoder: D) -> Result<Option<&'de RawValue>, D::Error> {
    <&RawValue>::deserialize(decoder).map(Some)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
enum ArgumentKind {
    Json,
    Invalid,
}

#[derive(Deserialize)]
struct Request<'a> {
    #[serde(borrow)]
    arguments: Arguments<'a>,
}

/// The JSON text of the arguments in an accepted call, as the trace shows it.
pub(in crate::run_engine) fn argument_text(packet: &str) -> Option<&str> {
    let request: Request<'_> = serde_json::from_str(packet).ok()?;
    request.arguments.value.map(RawValue::get)
}

impl<'a> Arguments<'a> {
    pub(super) fn json(value: &'a RawValue) -> Self {
        Self {
            kind: ArgumentKind::Json,
            facts: 0,
            value: Some(value),
        }
    }

    pub(in crate::run_engine::program) fn valid(self) -> Option<&'a RawValue> {
        if matches!(self.kind, ArgumentKind::Invalid) || crate::js_json::graph::json_graph(0, self.facts, 0) != 1 {
            return None;
        }
        let value = self.value?;
        let raw = value.get();
        // A number expands to at most 32 bytes in ECMAScript spelling.
        (raw.len() <= 65_536 / 32 || crate::run_engine::wire::encoded_bytes(raw) <= 65_536).then_some(value)
    }
}
