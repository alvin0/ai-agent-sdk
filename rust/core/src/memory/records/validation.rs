use crate::{
    io::bridge::policy::{Effect, Fault},
    js_json_utf16::text_size,
    provider_http::policy::js_trim,
};
use serde_json::Value;

pub(crate) const ID: &str = "agent memory id must be non-empty, at most 256 characters, and contain no whitespace";
pub(crate) const CONTENT: &str = "agent memory content must be a non-empty string";

pub fn seed(host: &mut Effect<'_>) -> Result<(), Fault> {
    if host("hasId", Value::Null)? == true {
        validate_id_reads(host)?;
    }
    let kind = host("kind", Value::Null)?;
    if !valid_kind(&kind) {
        return Err(kind_fault(&host("kindDisplay", Value::Null)?));
    }
    if !host("content", Value::Null)?.is_string() {
        return Err(content_fault());
    }
    let content = host("content", Value::Null)?;
    selected_content(&content)
}

fn validate_id_reads(host: &mut Effect<'_>) -> Result<(), Fault> {
    if !host("id", Value::Null)?.is_string()
        || js_trim(text(&host("id", Value::Null)?)).is_empty()
        || text_size(text(&host("id", Value::Null)?)).0 > 256
        || text(&host("idDisplay", Value::Null)?).chars().any(whitespace)
    {
        return Err(id_fault());
    }
    Ok(())
}

pub(crate) fn valid_id(id: &str) -> bool {
    !id.is_empty() && text_size(id).0 <= 256 && !id.chars().any(whitespace)
}

pub fn selected_id(id: &Value) -> Result<(), Fault> {
    if !id.as_str().is_some_and(valid_id) {
        return Err(id_fault());
    }
    Ok(())
}

pub fn selected_kind(kind: &Value, host: &mut Effect<'_>) -> Result<(), Fault> {
    if valid_kind(kind) {
        return Ok(());
    }
    Err(kind_fault(&host("selectedKindDisplay", Value::Null)?))
}

pub(crate) fn valid_content(content: &str) -> bool {
    !js_trim(content).is_empty()
}

pub fn selected_content(content: &Value) -> Result<(), Fault> {
    if !content.as_str().is_some_and(valid_content) {
        return Err(content_fault());
    }
    Ok(())
}

pub fn timestamp(value: &Value, host: &mut Effect<'_>) -> Result<(), Fault> {
    let len = text_size(text(value)).0;
    if !value.is_string() || !(1..=64).contains(&len) || host("canonicalDate", value.clone())? != *value {
        return Err(Fault::new(
            "TypeError",
            "agent memory timestamps must be bounded ISO date strings",
        ));
    }
    Ok(())
}

pub fn capacity(status: f64, input: &Value, id: &Value, restoring: bool) -> Result<(), Fault> {
    let limit = |key| input.get(key).and_then(Value::as_f64).unwrap_or_default();
    if status >= 0.0 {
        return Ok(());
    }
    Err(match status {
        -1.0 => Fault::new("TypeError", format!("duplicate agent memory id '{}'", text(id))),
        -2.0 => Fault::new(
            "RangeError",
            format!(
                "agent memory item '{}' exceeds the {}-character limit",
                text(id),
                limit("maxItemChars")
            ),
        ),
        -3.0 => Fault::new(
            "RangeError",
            format!("agent memory reached its {}-item limit", limit("maxItems")),
        ),
        -4.0 => {
            let max = limit("maxStoredChars");
            let reason = if restoring {
                format!("agent memory snapshot exceeds the {max}-character limit")
            } else {
                format!("agent memory reached its {max}-character limit")
            };
            Fault::new("RangeError", reason)
        }
        _ => Fault::new("Error", "invalid memory capacity response"),
    })
}

fn valid_kind(kind: &Value) -> bool {
    matches!(
        kind.as_str(),
        Some("objective" | "constraint" | "decision" | "fact" | "progress" | "next-step")
    )
}

fn whitespace(ch: char) -> bool {
    u16::try_from(u32::from(ch)).is_ok_and(crate::js_text::is_js_whitespace)
}

pub(super) fn id_fault() -> Fault {
    Fault::new("TypeError", ID)
}

pub(super) fn content_fault() -> Fault {
    Fault::new("TypeError", CONTENT)
}

fn kind_fault(kind: &Value) -> Fault {
    Fault::new("TypeError", format!("unsupported agent memory kind '{}'", text(kind)))
}

pub(super) fn text(value: &Value) -> &str {
    value.as_str().unwrap_or_default()
}
