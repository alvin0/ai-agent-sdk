//! Validate the typed provider receipt before charging limits or mutating model state.
use crate::model::{ContentBlock, ExtraFields, KnownStreamChunk as Chunk, StreamChunk, UsageCounters};
use serde_json::Value;

const SAFE_INTEGER: u64 = 9_007_199_254_740_991;

pub(super) fn validate(chunk: &StreamChunk, max_nodes: Option<u64>) -> Result<(), String> {
    let chunk = match chunk {
        StreamChunk::Known(chunk) => chunk,
        StreamChunk::Extension { kind, fields } => return Err(extension(kind, fields)),
    };
    if let Chunk::BlockStart { index, .. }
    | Chunk::BlockEnd { index, .. }
    | Chunk::TextDelta { index, .. }
    | Chunk::ReasoningDelta { index, .. }
    | Chunk::ImageDelta { index, .. }
    | Chunk::ToolCallDelta { index, .. } = chunk
        && *index > SAFE_INTEGER
    {
        return Err("chunk index must be a non-negative safe integer".into());
    }
    match chunk {
        Chunk::BlockStart { block_type, .. } => require(!block_type.is_empty(), "blockType must be non-empty"),
        Chunk::TextDelta { extra, .. } => {
            choice(extra, "phase", &["commentary", "final-answer"], "text phase is invalid")
        }
        Chunk::ReasoningDelta { extra, .. } => choice(
            extra,
            "kind",
            &["summary", "content"],
            "reasoning delta kind is invalid",
        ),
        Chunk::ImageDelta { extra, .. } => require(
            extra.get("partialIndex").is_none_or(safe_number),
            "image partialIndex must be a non-negative safe integer",
        ),
        Chunk::ToolCallDelta { id, extra, .. } => require(
            !id.is_empty() && extra.get("name").is_none_or(Value::is_string),
            "tool-call delta fields are invalid",
        ),
        Chunk::Usage { usage, .. } => counters(usage, true),
        Chunk::UsageProgress { usage, .. } => counters(usage, false),
        Chunk::Finish { reason, .. }
            if reason.kind == "error" || (reason.kind == "aborted" && reason.fields.contains_key("failure")) =>
        {
            let failure = reason.fields.get("failure");
            require(
                failure
                    .and_then(|failure| failure.get("message"))
                    .is_some_and(Value::is_string)
                    && failure
                        .and_then(|failure| failure.get("code"))
                        .is_some_and(Value::is_string),
                "finish failure is invalid",
            )
        }
        Chunk::BlockEnd { block, .. } => blocks(block, max_nodes),
        Chunk::Finish { .. } => Ok(()),
    }
}

fn extension(kind: &str, fields: &ExtraFields) -> String {
    if fields.get("index").is_some_and(|index| !safe_number(index)) {
        return "chunk index must be a non-negative safe integer".into();
    }
    match kind {
        "" => "chunk must be an object with a type".into(),
        "text-delta" => "text delta must be a string".into(),
        "reasoning-delta" => "reasoning delta must be a string".into(),
        "block-start" => "blockType must be non-empty".into(),
        "block-end" => "block-end must contain a content block".into(),
        "tool-call-delta" => "tool-call delta fields are invalid".into(),
        "image-delta" => "image delta fields must be strings".into(),
        "finish" => "finish reason is invalid".into(),
        _ => format!("unknown chunk type '{kind}'"),
    }
}

fn counters(usage: &UsageCounters, required: bool) -> Result<(), String> {
    for (label, value, required) in [
        ("inputTokens", &usage.input_tokens, required),
        ("outputTokens", &usage.output_tokens, required),
        ("totalTokens", &usage.total_tokens, false),
        ("cacheReadTokens", &usage.cache_read_tokens, false),
        ("cacheWriteTokens", &usage.cache_write_tokens, false),
        ("reasoningTokens", &usage.reasoning_tokens, false),
    ] {
        if value.as_ref().map_or(required, |value| !safe_number(value)) {
            return Err(format!("usage {label} must be a non-negative safe integer"));
        }
    }
    Ok(())
}

fn safe_number(value: &Value) -> bool {
    value.as_u64().is_some_and(|value| value <= SAFE_INTEGER)
}

fn choice(fields: &ExtraFields, name: &str, choices: &[&str], message: &str) -> Result<(), String> {
    require(
        fields
            .get(name)
            .is_none_or(|value| value.as_str().is_some_and(|item| choices.contains(&item))),
        message,
    )
}

fn require(valid: bool, message: &str) -> Result<(), String> {
    if valid { Ok(()) } else { Err(message.into()) }
}

fn blocks(root: &ContentBlock, max_nodes: Option<u64>) -> Result<(), String> {
    let mut pending = vec![(root.kind.as_str(), &root.fields)];
    let mut count = 0;
    while let Some((kind, fields)) = pending.pop() {
        require(
            !kind.is_empty(),
            "content block must be an object with a non-empty type",
        )?;
        count += 1;
        if let Some(limit) = max_nodes.filter(|limit| count > *limit) {
            return Err(format!("content block tree exceeds {limit} nodes"));
        }
        block(kind, fields, &mut pending)?;
    }
    Ok(())
}

fn block<'a>(kind: &str, fields: &'a ExtraFields, pending: &mut Vec<(&'a str, &'a ExtraFields)>) -> Result<(), String> {
    match kind {
        "text" => {
            require(
                fields.get("text").is_some_and(Value::is_string),
                "text block text must be a string",
            )?;
            choice(
                fields,
                "phase",
                &["commentary", "final-answer"],
                "text block phase is invalid",
            )
        }
        "reasoning" => {
            require(
                fields.get("text").is_some_and(Value::is_string),
                "reasoning block text must be a string",
            )?;
            choice(
                fields,
                "kind",
                &["summary", "content"],
                "reasoning block kind is invalid",
            )
        }
        "tool-call" => require(
            non_empty(fields, "id")
                && non_empty(fields, "name")
                && fields.get("arguments").is_some_and(Value::is_string),
            "tool-call block fields are invalid",
        ),
        "tool-result" | "native-tool-call" => children(kind, fields, pending),
        "image" | "document" => source(kind, fields),
        _ => Ok(()),
    }
}

fn children<'a>(
    kind: &str,
    fields: &'a ExtraFields,
    pending: &mut Vec<(&'a str, &'a ExtraFields)>,
) -> Result<(), String> {
    let error = format!("{kind} block fields are invalid");
    let valid = if kind == "tool-result" {
        non_empty(fields, "toolCallId") && fields.get("isError").is_none_or(Value::is_boolean)
    } else {
        non_empty(fields, "id") && non_empty(fields, "name") && fields.get("status").is_none_or(Value::is_string)
    };
    require(valid, &error)?;
    let children = fields.get("content").and_then(Value::as_array).ok_or(error)?;
    for child in children.iter().rev() {
        let child_fields = child
            .as_object()
            .ok_or("content block must be an object with a non-empty type")?;
        let kind = child_fields
            .get("type")
            .and_then(Value::as_str)
            .ok_or("content block must be an object with a non-empty type")?;
        pending.push((kind, child_fields));
    }
    Ok(())
}

fn non_empty(fields: &ExtraFields, key: &str) -> bool {
    fields
        .get(key)
        .and_then(Value::as_str)
        .is_some_and(|value| !value.is_empty())
}

fn source(label: &str, fields: &ExtraFields) -> Result<(), String> {
    let source = fields
        .get("source")
        .and_then(Value::as_object)
        .ok_or_else(|| format!("{label} block source is invalid"))?;
    let kind = source
        .get("kind")
        .and_then(Value::as_str)
        .ok_or_else(|| format!("{label} block source is invalid"))?;
    let string = |key| source.get(key).is_some_and(Value::is_string);
    match kind {
        "base64" => require(
            string("data") && string("mediaType"),
            &format!("base64 {label} source is invalid"),
        ),
        "url" => require(string("url"), &format!("URL {label} source is invalid")),
        "file" => require(string("fileId"), &format!("file {label} source is invalid")),
        _ => Err(format!("{label} source kind is invalid")),
    }
}
