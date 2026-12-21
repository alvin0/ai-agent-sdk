use crate::io::bridge::policy::{Effect, Fault};
use serde_json::{Value, json};

struct Validator<'a, 'host> {
    host: &'a mut Effect<'host>,
}

type Result<T = ()> = std::result::Result<T, Fault>;

pub fn dispatch(limit: &Value, host: &mut Effect<'_>) -> Result<Value> {
    let mut validator = Validator { host };
    let root = (validator.host)("root", Value::Null)?;
    if let Some(kind) = limit.get("kind").and_then(Value::as_str) {
        validator.chunk_body(
            &root,
            Some(kind),
            limit.get("limit").and_then(Value::as_f64).unwrap_or(f64::INFINITY),
        )?;
    } else {
        validator.chunk(&root, limit.as_f64().unwrap_or(f64::INFINITY))?;
    }
    Ok(Value::Null)
}

fn require(valid: bool, message: impl Into<String>) -> Result {
    if valid {
        Ok(())
    } else {
        Err(Fault::new("TypeError", message))
    }
}

fn tag(value: &Value, kind: &str) -> bool {
    value.get(0).and_then(Value::as_str) == Some(kind)
}

fn text(value: &Value) -> Option<&str> {
    value.get(1).and_then(Value::as_str).filter(|_| tag(value, "string"))
}

fn safe_integer(value: &Value) -> bool {
    tag(value, "number") && value.get(1).and_then(Value::as_f64).is_some_and(is_safe_integer)
}

fn is_safe_integer(number: f64) -> bool {
    number.fract() == 0.0 && (-9_007_199_254_740_991.0..=9_007_199_254_740_991.0).contains(&number)
}

/// The hot delta shapes use numeric facts and preserve the JavaScript read order.
pub fn validate_header<E>(mut read: impl FnMut(u32) -> std::result::Result<f64, E>) -> std::result::Result<f64, E> {
    if read(0)? == 0.0 {
        return Ok(-1.0);
    }
    if read(1)? != 0.0 && (!is_safe_integer(read(2)?) || read(3)? != 0.0) {
        return Ok(-2.0);
    }
    let kind = read(4)?;
    if kind == 1.0 {
        let valid_text = read(5)? != 0.0;
        let valid_phase = read(6)? != 0.0;
        return Ok(if !valid_text {
            -3.0
        } else if !valid_phase {
            -4.0
        } else {
            0.0
        });
    }
    if kind == 2.0 {
        return Ok(if read(5)? == 0.0 {
            -5.0
        } else if read(7)? == 0.0 {
            -6.0
        } else {
            0.0
        });
    }
    Ok(kind)
}

fn safe_index(value: &Value) -> bool {
    safe_integer(value) && value.get(1).and_then(Value::as_f64).is_some_and(|number| number >= 0.0)
}

fn is_object(value: &Value) -> bool {
    tag(value, "object") || tag(value, "array")
}

fn optional_choice(value: &Value, values: &[&str], error: &str) -> Result {
    require(
        tag(value, "undefined") || text(value).is_some_and(|name| values.contains(&name)),
        error,
    )
}

impl Validator<'_, '_> {
    fn field(&mut self, object: &Value, key: &str) -> Result<Value> {
        (self.host)("field", json!([object.get(2), key]))
    }

    fn string_field(&mut self, object: &Value, key: &str, error: &str) -> Result {
        require(tag(&self.field(object, key)?, "string"), error)
    }

    fn non_empty(&mut self, object: &Value, key: &str, error: &str) -> Result {
        require(
            text(&self.field(object, key)?).is_some_and(|value| !value.is_empty()),
            error,
        )
    }

    fn repeated_non_empty(&mut self, object: &Value, key: &str, error: &str) -> Result {
        self.string_field(object, key, error)?;
        let empty = (self.host)("emptyField", json!([object.get(2), key]))?;
        require(empty != true, error)
    }

    fn strings(&mut self, object: &Value, fields: &[&str], error: &str) -> Result {
        for field in fields {
            self.string_field(object, field, error)?;
        }
        Ok(())
    }

    fn chunk(&mut self, chunk: &Value, max_nodes: f64) -> Result {
        let header_error = "chunk must be an object with a type";
        require(is_object(chunk), header_error)?;
        self.string_field(chunk, "type", header_error)?;
        if (self.host)("hasIndex", json!(chunk.get(2)))?.as_bool() == Some(true) {
            let error = "chunk index must be a non-negative safe integer";
            require(safe_integer(&self.field(chunk, "index")?), error)?;
            let negative = (self.host)("indexNegative", json!(chunk.get(2)))?;
            require(negative != true, error)?;
        }
        let kind = self.field(chunk, "type")?;
        self.chunk_body(chunk, text(&kind), max_nodes)
    }

    fn chunk_body(&mut self, chunk: &Value, kind: Option<&str>, max_nodes: f64) -> Result {
        match kind {
            Some("block-start") => self.non_empty(chunk, "blockType", "blockType must be non-empty"),
            Some("text-delta") => self.text_block(chunk, "text delta must be a string", "text phase is invalid"),
            Some("reasoning-delta") => self.reasoning(
                chunk,
                "reasoning delta must be a string",
                "reasoning delta kind is invalid",
            ),
            Some("image-delta") => self.image_delta(chunk),
            Some("tool-call-delta") => self.tool_delta(chunk),
            Some("block-end") => self.block_end(chunk, max_nodes),
            Some("usage") => self.usage(chunk),
            Some("usage-progress") => self.usage_progress(chunk),
            Some("finish") => self.finish(chunk),
            _ => {
                let value = (self.host)("typeString", json!(chunk.get(2)))?;
                Err(Fault::new(
                    "TypeError",
                    format!("unknown chunk type '{}'", value.as_str().unwrap_or_default()),
                ))
            }
        }
    }

    fn text_block(&mut self, object: &Value, text_error: &str, phase_error: &str) -> Result {
        let value = self.field(object, "text")?;
        let phase = self.field(object, "phase")?;
        require(tag(&value, "string"), text_error)?;
        optional_choice(&phase, &["commentary", "final-answer"], phase_error)
    }

    fn reasoning(&mut self, object: &Value, error: &str, kind_error: &str) -> Result {
        self.string_field(object, "text", error)?;
        optional_choice(&self.field(object, "kind")?, &["summary", "content"], kind_error)
    }

    fn tool_delta(&mut self, chunk: &Value) -> Result {
        let error = "tool-call delta fields are invalid";
        self.repeated_non_empty(chunk, "id", error)?;
        if !tag(&self.field(chunk, "name")?, "undefined") {
            self.string_field(chunk, "name", error)?;
        }
        self.string_field(chunk, "argumentsDelta", error)
    }

    fn image_delta(&mut self, chunk: &Value) -> Result {
        self.strings(
            chunk,
            &["itemId", "data", "mediaType"],
            "image delta fields must be strings",
        )?;
        let index = self.field(chunk, "partialIndex")?;
        require(
            tag(&index, "undefined") || safe_index(&index),
            "image partialIndex must be a non-negative safe integer",
        )
    }

    fn finish(&mut self, chunk: &Value) -> Result {
        let reason = self.field(chunk, "reason")?;
        let error = "finish reason is invalid";
        require(is_object(&reason), error)?;
        self.string_field(&reason, "kind", error)?;
        let is_error = text(&self.field(&reason, "kind")?) == Some("error");
        if is_error || text(&self.field(&reason, "kind")?) == Some("aborted") {
            let error = "finish failure is invalid";
            let failure = self.field(&reason, "failure")?;
            require(is_object(&failure) || tag(&failure, "null"), error)?;
            let not_null = self.field(&reason, "failure")?;
            require(!tag(&not_null, "null"), error)?;
            let message = self.field(&reason, "failure")?;
            self.string_field(&message, "message", error)?;
            let code = self.field(&reason, "failure")?;
            self.string_field(&code, "code", error)?;
        }
        Ok(())
    }

    fn usage(&mut self, chunk: &Value) -> Result {
        for field in ["inputTokens", "outputTokens"] {
            self.usage_count(chunk, field)?;
        }
        let progress = (self.host)("usageSnapshot", json!(chunk.get(2)))?;
        self.usage_progress(&progress)
    }

    fn usage_progress(&mut self, chunk: &Value) -> Result {
        for field in [
            "inputTokens",
            "outputTokens",
            "totalTokens",
            "cacheReadTokens",
            "cacheWriteTokens",
            "reasoningTokens",
        ] {
            let usage = self.field(chunk, "usage")?;
            if !tag(&self.field(&usage, field)?, "undefined") {
                self.usage_count(chunk, field)?;
            }
        }
        Ok(())
    }

    fn usage_count(&mut self, chunk: &Value, field: &str) -> Result {
        let usage = self.field(chunk, "usage")?;
        require(
            safe_index(&self.field(&usage, field)?),
            format!("usage {field} must be a non-negative safe integer"),
        )
    }

    fn block_end(&mut self, chunk: &Value, max_nodes: f64) -> Result {
        let error = "block-end must contain a content block";
        let block = self.field(chunk, "block")?;
        require(is_object(&block) || tag(&block, "null"), error)?;
        require(!tag(&self.field(chunk, "block")?, "null"), error)?;
        let block = self.field(chunk, "block")?;
        self.string_field(&block, "type", error)?;
        let block = self.field(chunk, "block")?;
        let mut nodes = vec![block];
        let mut count = 0.0;
        while let Some(block) = nodes.pop() {
            let error = "content block must be an object with a non-empty type";
            require(tag(&block, "object"), error)?;
            self.repeated_non_empty(&block, "type", error)?;
            count += 1.0;
            require(
                count <= max_nodes,
                format!("content block tree exceeds {max_nodes} nodes"),
            )?;
            let kind = self.field(&block, "type")?;
            self.block(&block, text(&kind).unwrap_or_default(), &mut nodes)?;
        }
        Ok(())
    }

    fn block(&mut self, block: &Value, kind: &str, nodes: &mut Vec<Value>) -> Result {
        match kind {
            "text" => self.text_block(block, "text block text must be a string", "text block phase is invalid"),
            "reasoning" => self.reasoning(
                block,
                "reasoning block text must be a string",
                "reasoning block kind is invalid",
            ),
            "image" | "document" => self.source(block, kind),
            "tool-call" => {
                let error = "tool-call block fields are invalid";
                self.repeated_non_empty(block, "id", error)?;
                self.repeated_non_empty(block, "name", error)?;
                self.string_field(block, "arguments", error)
            }
            "tool-result" | "native-tool-call" => self.children(block, kind, nodes),
            _ => Ok(()),
        }
    }

    fn children(&mut self, block: &Value, kind: &str, nodes: &mut Vec<Value>) -> Result {
        let error = format!("{kind} block fields are invalid");
        if kind == "tool-result" {
            self.repeated_non_empty(block, "toolCallId", &error)?;
            require(tag(&self.field(block, "content")?, "array"), &error)?;
            if !tag(&self.field(block, "isError")?, "undefined") {
                require(tag(&self.field(block, "isError")?, "boolean"), &error)?;
            }
        } else {
            self.repeated_non_empty(block, "id", &error)?;
            self.repeated_non_empty(block, "name", &error)?;
            if !tag(&self.field(block, "status")?, "undefined") {
                self.string_field(block, "status", &error)?;
            }
            require(tag(&self.field(block, "content")?, "array"), &error)?;
        }
        let children = self.field(block, "content")?;
        let reversed = (self.host)("reverse", json!(children.get(2)))?;
        nodes.extend(reversed.as_array().into_iter().flatten().cloned());
        Ok(())
    }

    fn source(&mut self, block: &Value, label: &str) -> Result {
        let source = self.field(block, "source")?;
        let error = format!("{label} block source is invalid");
        require(tag(&source, "object"), &error)?;
        self.string_field(&source, "kind", &error)?;
        if text(&self.field(&source, "kind")?) == Some("base64") {
            return self.strings(
                &source,
                &["data", "mediaType"],
                &format!("base64 {label} source is invalid"),
            );
        }
        if text(&self.field(&source, "kind")?) == Some("url") {
            return self.string_field(&source, "url", &format!("URL {label} source is invalid"));
        }
        if text(&self.field(&source, "kind")?) == Some("file") {
            return self.string_field(&source, "fileId", &format!("file {label} source is invalid"));
        }
        Err(Fault::new("TypeError", format!("{label} source kind is invalid")))
    }
}
