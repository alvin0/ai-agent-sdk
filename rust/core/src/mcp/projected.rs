//! Forward the JSON tokens of successful text and reasoning results. Keep
//! the complete renderer for errors, absent values, images and data blocks.
use crate::js_json_utf16::{decode_with, encode};
use serde::Deserialize;
use serde_json::value::RawValue;

#[derive(Deserialize)]
struct Success<'a> {
    #[serde(borrow)]
    content: Vec<Block<'a>>,
    #[serde(default, rename = "isError")]
    failed: bool,
    value: &'a RawValue,
}

#[derive(Deserialize)]
struct Block<'a> {
    #[serde(rename = "type")]
    kind: &'a str,
    text: &'a RawValue,
}

fn render(packet: &str) -> Option<String> {
    let success: Success<'_> = serde_json::from_str(packet).ok()?;
    if success.failed || success.content.is_empty() {
        return None;
    }
    let mut out = String::with_capacity(packet.len() + 32);
    out.push_str(r#"{"content":["#);
    for (index, block) in success.content.iter().enumerate() {
        if !matches!(block.kind, "text" | "reasoning") {
            return None;
        }
        if index != 0 {
            out.push(',');
        }
        out.push_str(r#"{"type":"text","text":"#);
        out.push_str(block.text.get());
        out.push('}');
    }
    out.push_str(r#"],"structuredContent":"#);
    out.push_str(success.value.get());
    out.push('}');
    Some(out)
}

/// Admit the serialized frame before the host touches any projection getters.
/// JSON number = mask for the descriptor reader, object = terminal MCP error.
#[must_use]
pub fn tool_frame(encoded: &str, limit: f64, output: bool) -> String {
    let bytes = encoded.len() as f64;
    let rejection = if output {
        (bytes > limit).then(|| super::output_too_large(limit))
    } else {
        super::admit_js_tool(bytes, limit, None).err()
    };
    rejection.map_or_else(
        || crate::js_json::graph::LOSSY.to_string(),
        |error| error.get("result").unwrap_or(&serde_json::Value::Null).to_string(),
    )
}

/// Convert an admitted host projection to an MCP result.
pub fn project_result(packet: &str) -> serde_json::Result<String> {
    if let Some(frame) = render(packet) {
        return Ok(frame);
    }
    let value = serde_json::from_str(&encode(packet))?;
    let reply = super::finish_js_tool(&value);
    Ok(decode_with(
        reply.get("result").unwrap_or(&serde_json::Value::Null).to_string(),
        false,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn frame_counts_utf8_and_refuses_before_projection() {
        for (output, code) in [(false, "INPUT_TOO_LARGE"), (true, "OUTPUT_TOO_LARGE")] {
            assert_eq!(tool_frame("🦀", 4.0, output), crate::js_json::graph::LOSSY.to_string());
            assert!(tool_frame("🦀", 3.0, output).contains(code));
        }
    }

    #[test]
    fn result_order_and_optional_fields() -> serde_json::Result<()> {
        for packet in [
            concat!(
                r#"{"content":[{"type":"text","text":"\ud800"},{"type":"reasoning","text":"ok"}]"#,
                r#","isError":false,"value":{"z":1,"a":2}}"#
            ),
            r#"{"content":[{"type":"text","text":"x"}],"value":null}"#,
            r#"{"content":[],"isError":false}"#,
            r#"{"content":[],"isError":true,"error":{"code":"x","message":"fail"}}"#,
        ] {
            let value = serde_json::from_str(&encode(packet))?;
            let reply = super::super::finish_js_tool(&value);
            assert_eq!(
                project_result(packet)?,
                decode_with(
                    reply.get("result").unwrap_or(&serde_json::Value::Null).to_string(),
                    false
                )
            );
        }
        Ok(())
    }
}
