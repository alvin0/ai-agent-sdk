use serde_json::{Value, json};

use crate::io::{AbortSignal, Host};

use super::{JsonField, TextEncoding, effects::call};

pub(super) fn request_fits(input: &Value) -> Value {
    let max = input.field("limit").as_u64().unwrap_or_default();
    json!(input.field("bytes").as_u64().is_some_and(|bytes| bytes <= max))
}

pub(crate) fn http_failure(input: &Value) -> Value {
    if input.field("response").as_bool() == Some(true) {
        http_error(-32603, "MCP response exceeds maxResponseBytes")
    } else {
        http_error(-32600, "MCP request exceeds maxRequestBytes")
    }
}

fn http_error(code: i32, message: &str) -> Value {
    json!({"jsonrpc": "2.0", "id": null, "error": {"code": code, "message": message}})
}

fn tool_error(code: &str, message: &str) -> Value {
    json!({
        "isError": true,
        "content": [text(format!("Error: {message}"))],
        "structuredContent": {"error": {"message": message, "code": code}},
    })
}

pub(super) fn failure(code: &str, message: &str) -> Value {
    json!({"failure": code, "result": tool_error(code, message)})
}

pub async fn tool(host: &impl Host, input: &Value, signal: &AbortSignal) -> Result<Value, Value> {
    tool_with_encoding(host, input, signal, TextEncoding::Unicode).await
}

pub(super) async fn tool_with_encoding(
    host: &impl Host,
    input: &Value,
    signal: &AbortSignal,
    encoding: TextEncoding,
) -> Result<Value, Value> {
    let output_limit = match admit_tool(input) {
        Ok(limit) => limit,
        Err(result) => return Ok(result),
    };
    let reply = call(host, "executeTool", json!(output_limit), signal).await?;
    Ok(finish_tool(&reply, output_limit, encoding))
}

/// Admission and completion are shared between the effect host and the
/// in-process JS adapter. Only the latter already has a running effect scope.
pub(crate) fn admit_tool(input: &Value) -> Result<u64, Value> {
    let input_limit = input.field("maxInputBytes").as_u64().unwrap_or_default();
    let output_limit = input.field("maxOutputBytes").as_u64().unwrap_or_default();
    let missing = (input.field("hasCatalog").as_bool() != Some(true)).then(|| input.field("name"));
    admit(
        input.field("argsBytes").as_u64().unwrap_or_default(),
        input_limit,
        missing,
    )?;
    Ok(output_limit)
}

pub(crate) fn unknown_tool(value: &Value) -> Value {
    let name = value.as_str().unwrap_or_default();
    failure("UNKNOWN_TOOL", &format!("tool '{name}' is not available"))
}

fn admit<N: PartialOrd + std::fmt::Display>(bytes: N, limit: N, missing: Option<&Value>) -> Result<(), Value> {
    if bytes > limit {
        return Err(failure(
            "INPUT_TOO_LARGE",
            &format!("tool input exceeds the {limit}-byte limit"),
        ));
    }
    if let Some(value) = missing {
        return Err(unknown_tool(value));
    }
    Ok(())
}

#[cfg(feature = "js-glue")]
pub(crate) fn admit_js_tool(bytes: f64, limit: f64, missing: Option<&Value>) -> Result<(), Value> {
    admit(bytes, limit, missing)
}

#[cfg(feature = "js-glue")]
pub(crate) fn finish_js_tool(tool: &Value) -> Value {
    render_tool(tool, TextEncoding::JavaScript)
}

/// Compare the measured frame once, before invoking the block renderer.
pub(crate) fn reject_output<N: PartialOrd + std::fmt::Display>(bytes: N, limit: N) -> Option<Value> {
    (bytes > limit).then(|| output_too_large(limit))
}

fn output_too_large(limit: impl std::fmt::Display) -> Value {
    failure(
        "OUTPUT_TOO_LARGE",
        &format!("tool result exceeds the {limit}-byte limit"),
    )
}

pub(super) fn finish_tool(reply: &Value, output_limit: u64, encoding: TextEncoding) -> Value {
    if let Some(error) = reject_output(reply.field("bytes").as_u64().unwrap_or_default(), output_limit) {
        return error;
    }
    render_tool(reply.field("tool"), encoding)
}

fn render_tool(tool: &Value, encoding: TextEncoding) -> Value {
    let lossless = tool.get("losslessBlocks").and_then(Value::as_array);
    let mut content: Vec<Value> = tool
        .field("content")
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
        .map(|(index, block)| {
            let valid = lossless.and_then(|facts| facts.get(index)).and_then(Value::as_bool);
            render_content(block, encoding, valid.unwrap_or(true))
        })
        .collect();
    let failure = tool.field("isError").as_bool() == Some(true);
    if content.is_empty() {
        let fallback = if failure {
            tool.field("error").field("message").as_str().unwrap_or_default()
        } else {
            "(no output)"
        };
        content.push(text(fallback));
    }
    if failure {
        let error = tool.field("error");
        return json!({
            "failure": error.field("code"),
            "result": {"isError": true, "content": content, "structuredContent": {"error": error}},
        });
    }
    let mut result = json!({"content": content});
    if let Some(value) = tool.get("value")
        && let Some(fields) = result.as_object_mut()
    {
        fields.insert("structuredContent".into(), value.clone());
    }
    json!({"result": result})
}

fn render_content(block: &Value, encoding: TextEncoding, lossless: bool) -> Value {
    if matches!(block.field("type").as_str(), Some("text" | "reasoning")) {
        return json!({"type": "text", "text": block.field("text")});
    }
    if block.field("type").as_str() == Some("image") {
        let source = block.field("source");
        match source.field("kind").as_str() {
            Some("base64") => {
                return json!({
                    "type": "image", "data": source.field("data"), "mimeType": source.field("mediaType"),
                });
            }
            Some("url") => return text(format!("[image]({})", source.field("url").as_str().unwrap_or_default())),
            Some("file") => {
                return text(format!(
                    "[image file: {}]",
                    source.field("fileId").as_str().unwrap_or_default()
                ));
            }
            _ => {}
        }
    }
    // Only the catch-all JSON rendering must be lossless. Optional properties
    // outside the fields used by text, reasoning and images are irrelevant.
    if lossless {
        text(encoding.json_text(block, false))
    } else {
        text(encoding.json_text(&json!({"type":block.field("type")}), false))
    }
}

fn text(value: impl Into<String>) -> Value {
    json!({"type": "text", "text": value.into()})
}
