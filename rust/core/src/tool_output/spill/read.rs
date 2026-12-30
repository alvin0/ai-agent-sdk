//! Validate retrieval calls without executing a store operation.
use super::{SPILL_TOOL_NAME, SpillSlice};
use crate::run_engine::agent::{Error, ToolSchema};
use serde_json::{Value, json};

/// Default number of code points per page when no limit is supplied.
pub const PAGE_SIZE: u32 = 8_000;
/// Reading the store is safe to schedule in parallel with other reads.
pub const MODE: crate::run_engine::ToolMode = crate::run_engine::ToolMode::Parallel;
const SEARCH_LIMIT: u32 = 200;
pub(crate) const DESCRIPTION: &str = concat!(
    "Read or search the full output of an earlier tool call that was too large to",
    " show in full. Pass the locator from that result. Use pattern to find matching lines,",
    " or offset/limit to page through it."
);
pub(crate) const EXPIRED: &str = concat!(
    "Saved output is unavailable; the locator may have expired. This does not mean",
    " the original operation failed. Check an existing receipt or current state.",
    " Repeat the operation only when the host confirms it is safe."
);

pub(crate) fn parameters(default_limit: &str) -> Value {
    json!({
        "type": "object",
        "properties": {
            "locator": {"type": "string", "description": "The locator printed with the shortened result."},
            "offset": {"type": "number", "description": "Character offset to start reading from."},
            "limit": {"type": "number", "description": format!("Characters to read; defaults to {default_limit}.")},
            "pattern": {
                "type": "string",
                "description": "Regular expression matched per line; returns matching lines with numbers."
            }
        },
        "required": ["locator"],
        "additionalProperties": false
    })
}

/// The retrieval descriptor is advertised next to the agent's tools.
pub fn schema(default_limit: u32) -> ToolSchema {
    ToolSchema {
        name: SPILL_TOOL_NAME.into(),
        description: DESCRIPTION.into(),
        parameters: parameters(&default_limit.to_string()),
        timeout: None,
    }
}

pub(crate) fn reserved(conflict: bool) -> Result<(), String> {
    if conflict {
        return Err(format!(
            "tool name \"{SPILL_TOOL_NAME}\" is reserved by the selected agent mode"
        ));
    }
    Ok(())
}

pub(crate) fn object(valid: bool) -> Result<(), String> {
    valid.then_some(()).ok_or_else(|| "arguments must be an object".into())
}

pub(crate) fn locator(nonempty: bool) -> Result<(), String> {
    nonempty
        .then_some(())
        .ok_or_else(|| "locator must be a non-empty string".into())
}

pub(crate) fn number(key: &str, value: Option<f64>) -> Result<f64, String> {
    value
        .filter(|n| n.is_finite() && *n >= 0.0)
        .map(f64::floor)
        .ok_or_else(|| format!("{key} must be a non-negative number"))
}

pub(crate) fn pattern(nonempty: Option<bool>) -> Result<bool, String> {
    nonempty.ok_or_else(|| "pattern must be a string".into())
}

pub(crate) fn next(offset: f64, points: f64, total: f64) -> Option<f64> {
    let end = offset + points;
    (end < total).then_some(end)
}

/// A parsed operation. Offsets and lengths are measured in code points.
pub enum Read {
    /// Page from the locator. The store may clamp the offset to the end.
    Page {
        /// Original key supplied by the model.
        locator: String,
        /// First character, zero by default.
        offset: u32,
        /// Requested character count, 8,000 by default.
        limit: u32,
    },
    /// Search for a non-empty expression.
    Search {
        /// Original key supplied by the model.
        locator: String,
        /// ECMAScript expression without flags.
        pattern: String,
        /// Maximum number of matching lines, 200.
        limit: u32,
    },
}

fn numeric(input: &Value, key: &str, default: u32) -> Result<u32, String> {
    let Some(value) = input.get(key) else {
        return Ok(default);
    };
    let rounded = number(key, value.as_f64())?;
    Ok(u32::try_from(crate::composition::observation_counter(rounded, 0.0)).unwrap_or(u32::MAX))
}

pub(crate) fn search_limit(provided: bool) -> Option<u32> {
    provided.then_some(SEARCH_LIMIT)
}

/// Validate in property order and choose between reading and searching.
pub fn parse(input: &Value, default_limit: u32) -> Result<Read, Error> {
    plan(input, default_limit).map_err(|message| Error::Tool {
        code: "INVALID_ARGUMENTS".into(),
        message,
    })
}

fn plan(input: &Value, default_limit: u32) -> Result<Read, String> {
    object(input.is_object() || input.is_array())?;
    let key = input.get("locator").and_then(Value::as_str);
    locator(key.is_some_and(|s| !s.is_empty()))?;
    let locator = key.unwrap_or_default().to_owned();
    let offset = numeric(input, "offset", 0)?;
    let limit = numeric(input, "limit", default_limit)?;
    if let Some(value) = input.get("pattern") {
        let value = value.as_str();
        if let Some(limit) = search_limit(pattern(value.map(|s| !s.is_empty()))?) {
            return Ok(Read::Search {
                locator,
                pattern: value.unwrap_or_default().to_owned(),
                limit,
            });
        }
    }
    Ok(Read::Page { locator, offset, limit })
}

fn missing(locator: String) -> Value {
    json!({"locator":locator,"error":EXPIRED})
}

/// Format a successful search or a normal expiration.
pub fn matches(locator: String, lines: Option<Vec<String>>) -> Value {
    let Some(lines) = lines else { return missing(locator) };
    json!({"locator":locator,"matches":lines})
}

/// Format a page and compute the cursor from the actual number of characters returned.
pub fn page(locator: String, slice: Option<SpillSlice>) -> Value {
    let Some(slice) = slice else { return missing(locator) };
    let points = u32::try_from(slice.text.chars().count()).unwrap_or(u32::MAX);
    let end = next(f64::from(slice.offset), f64::from(points), f64::from(slice.total_chars))
        .map(|value| crate::composition::observation_counter(value, 0.0));
    json!({"locator":locator,"offset":slice.offset,"nextOffset":end,
            "totalChars":slice.total_chars,"text":slice.text})
}
