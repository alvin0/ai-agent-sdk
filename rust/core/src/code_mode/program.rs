use serde_json::{Value, json};

use crate::io::{AbortSignal, Host, HostError};

pub fn normalize(source: &str, sync: bool, encoded_source: bool) -> String {
    let body = fenced_body(source).unwrap_or(source).trim_matches(js_space);
    let arrow = async_arrow(skip_trivia(body));
    let literal = json!(body).to_string();
    let literal = if encoded_source {
        crate::js_json_utf16::decode_with(literal, false)
    } else {
        literal
    };
    format!(
        "const source = {literal}, arrow = {arrow}, sync = {sync};\n{}",
        include_str!("guest.js")
    )
}

fn skip_trivia(mut source: &str) -> &str {
    loop {
        source = source.trim_start_matches(js_space);
        if let Some(line) = source.strip_prefix("//") {
            source = line
                .find(['\r', '\n', '\u{2028}', '\u{2029}'])
                .and_then(|index| line.get(index..))
                .unwrap_or_default();
        } else if let Some((_, rest)) = source.strip_prefix("/*").and_then(|comment| comment.split_once("*/")) {
            source = rest;
        } else {
            return source;
        }
    }
}

fn async_arrow(head: &str) -> bool {
    head.strip_prefix("async")
        .and_then(|rest| rest.trim_start_matches(js_space).strip_prefix('('))
        .and_then(|rest| rest.trim_start_matches(js_space).strip_prefix(')'))
        .is_some_and(|rest| rest.trim_start_matches(js_space).starts_with("=>"))
}

fn fenced_body(source: &str) -> Option<&str> {
    let fenced = source.trim_matches(js_space).strip_prefix("```")?.strip_suffix("```")?;
    let (header, body) = fenced.split_once('\n')?;
    let language = header
        .strip_suffix('\r')
        .unwrap_or(header)
        .trim_end_matches([' ', '\t']);
    let language = language.to_ascii_lowercase().replace('ſ', "s");
    if !matches!(language.as_str(), "" | "js" | "ts" | "javascript") {
        return None;
    }
    let body = body.strip_suffix('\n')?;
    Some(body.strip_suffix('\r').unwrap_or(body))
}

pub(crate) fn js_space(character: char) -> bool {
    character == '\u{feff}' || (character.is_whitespace() && character != '\u{85}')
}

pub fn surface(direct: bool) -> Value {
    let (kind, prefix) = if direct {
        ("synchronous", "")
    } else {
        ("async", "await ")
    };
    let call = format!("{prefix}tools.name(args)");
    let body = format!("Body of a {kind} JavaScript function. Use {call} and end with return.");
    let description = [
        format!("Run a short {kind} JavaScript function body. Call tools with `{call}`."),
        "For an unknown output shape, first return a small sample such as `return rows[0]`.".into(),
        "Then filter, join and count inside the program. Never return bulk data to count yourself.".into(),
        format!("TOOLS lists granted tools and schemas. Use `{prefix}callTool(name, args)` for dynamic names."),
        format!("`{prefix}callToolResult(name, args, {{ retain: true }})` can return a handle."),
        format!("`{prefix}loadResult(handle)` reads it back later this turn."),
        "End with `return <json>` and return only the final answer.".into(),
    ]
    .join("\n");
    json!({
        "description": description,
        "body": body,
        "context": format!("Call these tools inside the program with {call}.\n")
    })
}

/// Run a prepared program using the host's isolated executor.
pub async fn run(host: &impl Host, input: Value, signal: &AbortSignal) -> Result<Value, HostError> {
    run_program(host, input, signal, false).await
}

async fn run_program(host: &impl Host, input: Value, signal: &AbortSignal, encoded: bool) -> Result<Value, HostError> {
    if input.get("engine").is_some_and(|value| value == "quickjs") {
        return host.call("executeProgram", input, signal).await;
    }
    let output = host.call("executeProgram", Value::Null, signal).await?;
    Ok(super::output::shape(
        output.get("run").unwrap_or(&Value::Null),
        &input,
        output.get("toolsUsed").unwrap_or(&Value::Null),
        encoded,
    ))
}

pub fn task(input: &str, sync: crate::io::bridge::SyncEffects) -> serde_json::Result<crate::io::bridge::BridgeTask> {
    let input = serde_json::from_str(&crate::js_json_utf16::encode(input))?;
    Ok(crate::io::bridge::BridgeTask::new(sync, |host, signal| async move {
        run_program(&host, input, &signal, true)
            .await
            .map_err(crate::io::bridge::callback_error)
    })
    .with_js_utf16(true))
}
