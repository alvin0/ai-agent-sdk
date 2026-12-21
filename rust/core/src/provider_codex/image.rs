use crate::provider_http::policy::{Fault, js_trim, string};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde_json::{Value, json};

pub(super) fn request(input: &Value) -> Result<Value, Fault> {
    for (field, at) in [("prompt", 0), ("model", 1)] {
        if js_trim(string(input.get(at))).is_empty() {
            return Err(Fault::type_error(format!(
                "Codex Images {field} must be a non-empty string"
            )));
        }
    }
    for (field, at, choices) in [
        ("quality", 2, &["auto", "low", "medium", "high"][..]),
        ("size", 3, &["auto", "1024x1024", "1536x1024", "1024x1536"][..]),
        ("background", 4, &["auto", "opaque", "transparent"][..]),
    ] {
        if let Some(input) = input.get(at).and_then(|value| value.get(0))
            && !input.as_str().is_some_and(|choice| choices.contains(&choice))
        {
            return Err(Fault::type_error(format!("Invalid Codex Images {field}")));
        }
    }
    let value = |at, default| {
        input
            .get(at)
            .and_then(|value| value.get(0))
            .and_then(Value::as_str)
            .map_or_else(|| json!(default), |value| json!(value))
    };
    Ok(json!(format!(
        r#"{{"model":{},"prompt":{},"n":1,"quality":{},"size":{},"background":{}}}"#,
        json!(input.get(1)),
        json!(input.get(0)),
        value(2, "auto"),
        value(3, "auto"),
        value(4, "opaque")
    )))
}

pub(super) fn decode(input: &Value) -> Result<Value, Fault> {
    let data = input.get("data").and_then(Value::as_array).and_then(|data| {
        let [entry] = data.as_slice() else { return None };
        entry.get("b64_json").and_then(Value::as_str)
    });
    let (data, media) = data.and_then(|data| Some((data, media_type(data)?))).ok_or_else(|| {
        Fault::coded(
            "CodexImageError",
            "CODEX_IMAGE_MALFORMED",
            "Codex Images returned invalid image data",
        )
    })?;
    Ok(json!({ "images": [{ "type": "image", "source": { "kind": "base64", "mediaType": media, "data": data } }] }))
}

fn media_type(data: &str) -> Option<&'static str> {
    let unpadded = data.trim_end_matches('=');
    if data.is_empty()
        || !data.len().is_multiple_of(4)
        || data.len() - unpadded.len() > 2
        || !unpadded
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/'))
    {
        return None;
    }
    let length = data.len() / 4 * 3 - (data.len() - unpadded.len());
    let head = STANDARD.decode(data.get(..48.min(data.len()))?).ok()?;
    let tail = STANDARD.decode(data.get(data.len().saturating_sub(24)..)?).ok()?;
    if head.starts_with(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR") && length > 57 && tail.ends_with(b"\0\0\0\0IEND\xaeB\x60\x82")
    {
        return Some("image/png");
    }
    if length <= 24 {
        return None;
    }
    if head.starts_with(b"\xff\xd8\xff") && tail.ends_with(b"\xff\xd9") {
        return Some("image/jpeg");
    }
    if (head.starts_with(b"GIF87a") || head.starts_with(b"GIF89a")) && tail.ends_with(b";") {
        return Some("image/gif");
    }
    if head.starts_with(b"RIFF")
        && head.get(8..12) == Some(b"WEBP")
        && matches!(head.get(12..16), Some(b"VP8 " | b"VP8L" | b"VP8X"))
        && let Some(size) = head.get(4..8).and_then(|bytes| <[u8; 4]>::try_from(bytes).ok())
        && usize::try_from(u32::from_le_bytes(size)).ok()?.checked_add(8) == Some(length)
    {
        return Some("image/webp");
    }
    None
}
