//! Borrow string tokens from host JSON. No field from a caller is treated as
//! syntax without first going through serde's JSON parser.
use serde::Deserialize;
use serde_json::value::RawValue;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Message<'a> {
    #[serde(borrow)]
    message_id: &'a RawValue,
    team_id: &'a RawValue,
    sender: &'a RawValue,
    sender_agent_id: &'a RawValue,
    content: Vec<Text<'a>>,
}

#[derive(Deserialize)]
struct Text<'a> {
    #[serde(rename = "type")]
    kind: &'a str,
    text: &'a RawValue,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Options<'a> {
    #[serde(borrow)]
    accepted_output_modes: Option<&'a RawValue>,
    history_length: Option<&'a RawValue>,
    request_metadata: Metadata<'a>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Metadata<'a> {
    #[serde(borrow)]
    team_id: &'a RawValue,
    sender: &'a RawValue,
}

fn string(value: &RawValue) -> Option<&str> {
    let raw = value.get();
    raw.starts_with('"').then_some(raw)
}

fn metadata(out: &mut String, team: &RawValue, sender: &RawValue) -> Option<()> {
    out.push_str(r#"{"teamId":"#);
    out.push_str(string(team)?);
    out.push_str(r#","sender":"#);
    out.push_str(string(sender)?);
    Some(())
}

/// Each optional null needs the general codec's null/absent distinction.
/// Images and data parts also use that codec.
fn text_frame(input: &str) -> Option<String> {
    let (msg, context, options): (Message<'_>, &RawValue, Options<'_>) = serde_json::from_str(input).ok()?;
    if input.contains(":null") {
        return None;
    }
    let mut out = String::with_capacity(input.len() + 320);
    out.push_str(r#"{"tenant":"","message":{"messageId":"#);
    out.push_str(string(msg.message_id)?);
    out.push_str(r#","contextId":"#);
    out.push_str(if context.get() == "null" {
        r#""""#
    } else {
        string(context)?
    });
    out.push_str(r#","taskId":"","role":1,"parts":["#);
    for (index, block) in msg.content.iter().enumerate() {
        if block.kind != "text" {
            return None;
        }
        if index != 0 {
            out.push(',');
        }
        out.push_str(r#"{"content":{"$case":"text","value":"#);
        out.push_str(string(block.text)?);
        out.push_str(r#"},"filename":"","mediaType":"text/plain"}"#);
    }
    out.push_str(r#"],"metadata":"#);
    metadata(&mut out, msg.team_id, msg.sender)?;
    out.push_str(r#","senderAgentId":"#);
    out.push_str(string(msg.sender_agent_id)?);
    out.push_str(r#"},"extensions":[],"referenceTaskIds":[]},"configuration":{"acceptedOutputModes":"#);
    out.push_str(
        options
            .accepted_output_modes
            .map_or(r#"["text/plain","application/json"]"#, RawValue::get),
    );
    out.push_str(r#","returnImmediately":false"#);
    if let Some(length) = options.history_length {
        out.push_str(r#","historyLength":"#);
        out.push_str(length.get());
    }
    out.push_str(r#"},"metadata":"#);
    metadata(
        &mut out,
        options.request_metadata.team_id,
        options.request_metadata.sender,
    )?;
    out.push_str("}}");
    Some(out)
}

pub(crate) fn frame(input: &str) -> Result<String, String> {
    text_frame(input).map_or_else(|| super::call_json("request", input), Ok)
}

type Reply<'a> = (u64, Vec<Option<&'a RawValue>>, &'a RawValue, &'a RawValue);

fn text_result(input: &str) -> Option<(String, Option<String>)> {
    // Joining two escaped surrogate halves can form one scalar and change
    // byte accounting. Preserve the general UTF-16 codec in that case.
    if input.contains("\\u") {
        return None;
    }
    let (role, parts, context, task): Reply<'_> = serde_json::from_str(input).ok()?;
    let mut out = String::with_capacity(input.len() + 80);
    out.push_str(r#"{"kind":"message","succeeded":"#);
    out.push_str(if role == super::messages::AGENT {
        "true"
    } else {
        "false"
    });
    out.push_str(r#","text":""#);
    for part in parts.into_iter().flatten() {
        out.push_str(part.get().strip_prefix('"')?.strip_suffix('"')?);
    }
    out.push_str(r#"","contextId":"#);
    let id = string(context)?;
    out.push_str(id);
    if string(task)? != r#""""# {
        out.push_str(r#","taskId":"#);
        out.push_str(task.get());
    }
    out.push('}');
    Some((out, (id.len() > 2).then(|| id.to_owned())))
}

pub(crate) fn result(input: &str) -> Result<(String, Option<String>), String> {
    if input.starts_with('[')
        && let Some(result) = text_result(input)
    {
        return Ok(result);
    }
    let value = super::messages::unary_result(input)?;
    let id = value
        .get("contextId")
        .filter(|id| id.as_str().is_some_and(|s| !s.is_empty()))
        .map(|id| crate::js_json_utf16::decode_with(id.to_string(), true));
    Ok((crate::js_json_utf16::decode_with(value.to_string(), true), id))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn borrowed_frames_preserve_order_and_escaped_text() -> Result<(), String> {
        for context in ["null", r#""ctx""#] {
            for extra in ["", r#""historyLength":4,"acceptedOutputModes":["text/plain"],"#] {
                let message = concat!(
                    r#"{"messageId":"\\","teamId":"team","sender":"lead","senderAgentId":"1""#,
                    r#","content":[{"type":"text","text":"🧪"},{"type":"text","text":"\ud800"}]}"#
                );
                let request = format!(
                    r#"[{message},{context},{{{extra}"requestMetadata":{{"teamId":"other","sender":"two"}}}}]"#
                );
                assert_eq!(
                    text_frame(&request),
                    Some(super::super::call_json("request", &request)?)
                );
            }
        }
        for input in [
            r#"[2,["a\"b",null,"🧪"],"ctx","task"]"#,
            r#"[1,["\ud83e","\uddea"],"",""]"#,
        ] {
            let value = super::super::messages::unary_result(input)?;
            assert_eq!(
                result(input)?.0,
                crate::js_json_utf16::decode_with(value.to_string(), true)
            );
        }
        Ok(())
    }
}
