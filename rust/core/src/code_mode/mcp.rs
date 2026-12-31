//! Public MCP discovery and publication rules shared by the two hosts.
use super::{CallStyle, ProgramTool, contract::render_declarations};
use crate::run_engine::agent::{Error, ToolSchema};
use serde_json::Value;

/// The single program's default public name on an MCP server.
pub(crate) const NAME: &str = "code";
pub(crate) const DESCRIPTION_TOO_LONG: &str = "MCP code tool description exceeds 16 KiB";
pub(crate) const PRIVATE_FAILURE: &str = "The program call failed";
const MAX_BYTES: u32 = 16 * 1024;

pub(crate) fn remaining(size: i64) -> i64 {
    i64::from(MAX_BYTES).saturating_sub(size)
}

pub(crate) fn space(room: f64) -> f64 {
    (room - 1.0).max(0.0)
}

pub(crate) fn describe(base: &str, declarations: &str) -> String {
    if declarations.is_empty() {
        base.to_owned()
    } else {
        format!("{base}\n{declarations}")
    }
}

/// How a failed grant declaration should appear in the MCP schema.
pub(crate) enum Recovery<T> {
    Propagate,
    Omit,
    Explain(T),
}

/// Only read a public grant error's message. Other failures retain the original object.
pub(crate) fn recover<T, E>(
    code: Option<&str>,
    maximum: f64,
    message: impl FnOnce() -> Result<(T, Option<f64>), E>,
) -> Result<Recovery<T>, E> {
    if code != Some("PROGRAM_GRANT_TOO_LARGE") {
        return Ok(Recovery::Propagate);
    }
    let (text, bytes) = message()?;
    if bytes.is_some_and(|size| size <= maximum) {
        Ok(Recovery::Explain(text))
    } else {
        Ok(Recovery::Omit)
    }
}

fn fallback(error: Error, maximum: f64) -> Result<String, Error> {
    let Error::Tool { code, message } = error else {
        return Err(error);
    };
    match recover(Some(&code), maximum, || {
        let bytes = u32::try_from(message.len()).ok().map(f64::from);
        Ok::<_, Error>((message.as_str(), bytes))
    })? {
        Recovery::Propagate => Err(Error::Tool { code, message }),
        Recovery::Omit => Ok(String::new()),
        Recovery::Explain(text) => Ok(text.to_owned()),
    }
}

pub(crate) fn schema(
    mut tool: ToolSchema,
    style: CallStyle,
    grant: Result<Vec<ProgramTool>, Error>,
) -> Result<ToolSchema, Error> {
    let bytes = i64::try_from(tool.description.len()).unwrap_or(i64::MAX);
    let room = u32::try_from(remaining(bytes)).map_err(|_| Error::config(DESCRIPTION_TOO_LONG))?;
    let maximum = space(f64::from(room));
    let declarations = match grant {
        Ok(tools) => render_declarations(&tools, style, Some(maximum)).map_err(|error| Error::config(error.message))?,
        Err(error) => fallback(error, maximum)?,
    };
    tool.description = describe(&tool.description, &declarations);
    let parameters = tool
        .parameters
        .as_object_mut()
        .ok_or_else(|| Error::config("Missing program schema"))?;
    parameters.insert("description".into(), Value::String(declarations));
    Ok(tool)
}
