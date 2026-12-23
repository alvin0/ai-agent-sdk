//! Answer-marker tests and tool-call repeat keys, each computed from one read of a JavaScript
//! string.

use std::fmt::Write as _;

use super::{Js, JsResult, Type};
use crate::{
    agent_mode::answer::marker, js_json_utf16, js_text::is_js_whitespace, repetition::tool_argument_fingerprint,
};

/// Marker tests of `marker::check`.
pub(super) const MARKER_PREFIX: u32 = 0;
pub(super) const MARKER_EXACT: u32 = 1;
pub(super) const MARKER_CONTAINS: u32 = 2;
pub(super) const MARKER_NONEMPTY_PREFIX: u32 = 4;

/// The UTF-16 units of a string. Reading text turns a lone surrogate into U+FFFD, so a string
/// that shows one is read again through its JSON form, which keeps the unit as an escape.
fn units<J: Js>(js: J, value: &J::Value) -> JsResult<J, Vec<u16>> {
    let text = js
        .text(value)
        .ok_or_else(|| js.error("TypeError", "Expected a string"))?;
    if !text.contains('\u{fffd}') {
        return Ok(text.encode_utf16().collect());
    }
    let encoded = js.text(&js.stringify(value.clone())?).unwrap_or_default();
    let text: String = serde_json::from_str(&js_json_utf16::encode(&encoded))
        .map_err(|error| js.error("TypeError", &error.to_string()))?;
    Ok(js_json_utf16::units(&text))
}

fn from_units<J: Js>(js: J, units: &[u16]) -> JsResult<J> {
    if let Ok(text) = String::from_utf16(units) {
        return Ok(js.string(&text));
    }
    let mut json = String::with_capacity(units.len() * 6 + 2);
    json.push('"');
    for unit in units {
        let _ = write!(json, "\\u{unit:04x}");
    }
    json.push('"');
    js.parse(js.string(&json))
}

/// Whether `text` passes one marker test.
pub(super) fn matches_marker<J: Js>(js: J, text: &J::Value, test: u32) -> JsResult<J, bool> {
    Ok(marker::check(&units(js, text)?, test))
}

/// `text` without answer markers, or the same value when it holds none.
pub(super) fn strip_marker<J: Js>(js: J, text: J::Value, trim: bool) -> JsResult<J> {
    let projected = marker::project(&units(js, &text)?, u32::from(trim));
    match projected.split_first() {
        Some((_, stripped)) => from_units(js, stripped),
        None => Ok(text),
    }
}

/// The key that identifies a repeated call: its tool name and argument fingerprint.
pub(super) fn repeat_key<J: Js>(js: J, call: &J::Value) -> JsResult<J> {
    let name = js.get_static(call, "toolName")?;
    let name = if js.type_of(&name) == Type::String {
        name
    } else {
        js.global_call("String", &[name])?
    };
    let mut key = units(js, &name)?;
    let arguments = units(js, &js.get_static(call, "rawArguments")?)?;
    key.push(u16::from(b':'));
    key.extend(tool_argument_fingerprint(trim(&arguments)).encode_utf16());
    from_units(js, &key)
}

/// `String.prototype.trim`.
fn trim(units: &[u16]) -> &[u16] {
    let text = |unit: &u16| !is_js_whitespace(*unit);
    let start = units.iter().position(text).unwrap_or(units.len());
    let end = units.iter().rposition(text).map_or(start, |last| last + 1);
    units.get(start..end).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::trim;

    #[test]
    fn trims_ecmascript_whitespace_and_keeps_surrogates() {
        assert_eq!(trim(&[0xfeff, 0x20, 0xd800, 0x20, 0x61, 0x2028]), [0xd800, 0x20, 0x61]);
        assert!(trim(&[0x20, 0x0a]).is_empty());
        assert!(trim(&[]).is_empty());
    }
}
