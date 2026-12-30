use super::{JsonField, TextEncoding};
use serde_json::{Value, json};

pub(super) fn normalize(result: &Value) -> Value {
    let mut normalized = json!({ "content": result.field("content") });
    if let Some(structured) = result.get("structuredContent")
        && let Some(fields) = normalized.as_object_mut()
    {
        fields.insert("structuredContent".into(), structured.clone());
    }
    normalized
}

pub(super) fn error_message(input: &Value) -> Value {
    let server = input.field("serverName").as_str().unwrap_or_default();
    let tool = input.field("toolName").as_str().unwrap_or_default();
    let text = input
        .field("result")
        .field("content")
        .as_array()
        .into_iter()
        .flatten()
        .filter(|block| block.field("type").as_str() == Some("text"))
        .filter_map(|block| block.field("text").as_str())
        .collect::<Vec<_>>()
        .join("\n");
    let text = trim(&text);
    let text = if text.is_empty() {
        "remote tool returned an error"
    } else {
        text
    };
    json!(format!("MCP tool '{server}/{tool}' failed: {text}"))
}

/// JavaScript's trim includes the BOM and excludes NEL.
pub(super) fn trim(value: &str) -> &str {
    value.trim_matches(|c: char| c == '\u{feff}' || (c.is_whitespace() && c != '\u{0085}'))
}

pub(super) fn render(value: Option<&Value>, encoding: TextEncoding) -> Value {
    match value {
        Some(value) if let Some(content) = value.field("content").as_array() => {
            if content.is_empty() {
                json!([text("(no output)")])
            } else {
                Value::Array(content.iter().map(|block| render_block(block, encoding)).collect())
            }
        }
        Some(value) => json!([text(encoding.json_text(value, true))]),
        None => json!([text("(no output)")]),
    }
}

fn render_block(block: &Value, encoding: TextEncoding) -> Value {
    let Some(kind) = block.field("type").as_str() else {
        return text(encoding.json_text(block, false));
    };
    match kind {
        "text" if let Some(value) = block.field("text").as_str() => text(value),
        "image"
            if let Some(data) = block.field("data").as_str()
                && let Some(media @ ("image/jpeg" | "image/png" | "image/gif" | "image/webp")) =
                    block.field("mimeType").as_str() =>
        {
            json!({"type": "image", "source": {"kind": "base64", "mediaType": media, "data": data}})
        }
        "resource" if let Some(value) = block.field("resource").field("text").as_str() => text(value),
        "resource_link" if let Some(uri) = block.field("uri").as_str() => {
            let name = block.field("name").as_str().unwrap_or(uri);
            text(format!("[MCP resource: {name}]({uri})"))
        }
        _ => text(encoding.json_text(block, true)),
    }
}

fn text(value: impl Into<String>) -> Value {
    json!({ "type": "text", "text": value.into() })
}
