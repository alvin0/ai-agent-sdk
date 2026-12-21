//! Validate the detached entry while its strings still borrow the packet.
//! Only fields of the closed wire envelopes need shape guards. Messages
//! and blocks retain arbitrary extension data in the original packet.
use super::Kind;
use crate::history::{
    content::{View, claim_message, ecmascript_space, valid_tool_result},
    validate_history_metadata,
};
use serde::Deserialize;
use std::{collections::HashSet, sync::Arc};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Candidate<'a> {
    seq: usize,
    #[serde(borrow)]
    event: View<'a>,
    surface_op: &'a str,
}

type Claim = (Kind, Arc<str>);

pub(super) fn admit(packet: &str, expected: usize, ids: &mut HashSet<Claim>) -> Option<bool> {
    let Candidate { seq, event, surface_op } = serde_json::from_str(packet).ok()?;
    if seq != expected || surface_op != "append" {
        return None;
    }
    let mut claims = Vec::new();
    let shape = match event.get("kind")?.text()? {
        "user" => {
            message(event.get("message")?, &mut claims)?;
            event.only(&["kind", "message"])
        }
        "assistant" => {
            message(event.get("message")?, &mut claims)?;
            assistant(&event)?;
            event.only(&["kind", "message", "interrupted", "usage", "omittedImages"])
        }
        "tool-call" => {
            let id = required(&event, "callId")?;
            required(&event, "name")?;
            event.get("rawArguments")?.text()?;
            claims.push((Kind::ToolCallEvent, id.into()));
            event.only(&["kind", "callId", "name", "rawArguments"])
        }
        "tool-result" => {
            let id = required(&event, "callId")?;
            let input = event.get("message")?;
            message(input, &mut claims)?;
            result(input, event.get("result")?, id)?;
            claims.push((Kind::ToolResultEvent, id.into()));
            event.only(&["kind", "message", "callId", "result"])
        }
        _ => false,
    };
    if !shape {
        return None;
    }
    // Roll back only this write on either an intra-row or prior duplicate.
    for (position, claim) in claims.iter().enumerate() {
        if !ids.insert(claim.clone()) {
            for previous in claims.iter().take(position) {
                ids.remove(previous);
            }
            return None;
        }
    }
    Some(event.get("message").is_some())
}

fn message(value: &View<'_>, claims: &mut Vec<Claim>) -> Option<()> {
    claim_message(value, &mut |kind, id| {
        let namespace = match kind {
            "message" => Kind::Message,
            "tool call" => Kind::AssistantTool,
            "native tool" => Kind::NativeTool,
            _ => return Err(crate::io::bridge::policy::Fault::new("TypeError", "unknown history ID")),
        };
        claims.push((namespace, id.into()));
        Ok(())
    })
    .ok()
}

fn result(input: &View<'_>, result: &View<'_>, id: &str) -> Option<()> {
    let source = input.get("source")?;
    let [block] = input.get("content")?.array()? else {
        return None;
    };
    if source.get("kind")?.text()? != "tool"
        || source.get("callId")?.text()? != id
        || input.get("role")?.text()? != "user"
        || block.get("type")?.text()? != "tool-result"
        || block.get("toolCallId")?.text()? != id
        || !valid_tool_result(result)
    {
        return None;
    }
    if let Some(error) = result.get("error")
        && (!matches!(result.get("isError"), Some(View::Bool(true))) || !error.only(&["message", "code"]))
    {
        return None;
    }
    result
        .only(&[
            "isError",
            "error",
            "meta",
            "content",
            "value",
            "additionalContext",
            "concludesTurn",
        ])
        .then_some(())
}

fn required<'a>(event: &'a View<'_>, key: &str) -> Option<&'a str> {
    let value = event.get(key)?.text()?;
    (!value.trim_matches(ecmascript_space).is_empty()).then_some(value)
}

fn number(field: Option<&View<'_>>) -> Option<f64> {
    field.map_or(Some(f64::NEG_INFINITY), View::number)
}

fn assistant(event: &View<'_>) -> Option<()> {
    let interrupted = event.get("interrupted");
    if interrupted.is_some_and(|value| !matches!(value, View::Bool(true))) {
        return None;
    }
    let usage = event.get("usage");
    if usage.is_some_and(|value| !matches!(value, View::Object(_))) {
        return None;
    }
    let omitted = number(event.get("omittedImages"))?;
    if omitted > f64::from(u32::MAX) {
        return None;
    }
    let counter = |key: &str| number(usage.and_then(|usage| usage.get(key)));
    let facts = [
        f64::from(interrupted.is_some()),
        f64::from(usage.is_some()),
        counter("inputTokens")?,
        counter("outputTokens")?,
        counter("totalTokens")?,
        counter("cacheReadTokens")?,
        counter("cacheWriteTokens")?,
        counter("reasoningTokens")?,
        omitted,
    ];
    (validate_history_metadata(1, &facts).ok()? == 0).then_some(())
}
#[cfg(test)]
mod tests {
    use super::super::{Journal, LimitsInput, WireFault};
    use serde_json::{Value, json};

    fn packet(seq: usize, event: &Value) -> String {
        json!({"seq":seq,"event":event,"surfaceOp":"append"}).to_string()
    }

    #[test]
    fn mixed_writes_reuse_claims_and_rejections_do_not_advance() -> Result<(), WireFault> {
        let mut journal = Journal::new(LimitsInput::default()).map_err(WireFault::Run)?;
        let user = json!({"kind":"user","message":{"id":"u","source":{"kind":"user"},"role":"user",
            "content":[{"type":"text","text":"read"}]}});
        let reply = |id: &str, call: &str, tokens: Value| {
            json!({
            "kind":"assistant","usage":{"inputTokens":tokens,"outputTokens":2},
            "message":{"id":id,"role":"assistant","source":{"kind":"model","provider":"p","model":"m"},
            "content":[{"type":"reasoning","text":"plan"},
                        {"type":"tool-call","id":call,"name":"read","arguments":"{}"}]}})
        };
        let assistant = reply("a", "t", json!(1));
        let call = json!({"kind":"tool-call","callId":"t","name":"read","rawArguments":"{}"});
        let result = json!({"kind":"tool-result","callId":"t","message":{"id":"r","role":"user",
            "source":{"kind":"tool","callId":"t"},"content":[{"type":"tool-result","toolCallId":"t","content":[]}]},
            "result":{"isError":false,"value":null,"content":[]}});
        let mut total = 0;
        for (seq, (event, arrays)) in (1..).zip([(&user, 1), (&assistant, 1), (&call, 0), (&result, 3)]) {
            let row = packet(seq, event);
            total += row.len() as u64;
            assert_eq!(journal.capture(&row, 0, arrays), Some(total));
            assert_eq!(journal.capture(&packet(seq + 1, event), 0, arrays), None);
        }
        let nested = |call, tokens| packet(5, &reply("a2", call, tokens));
        assert_eq!(journal.capture(&nested("t", json!(2)), 0, 1), None);
        assert_eq!(journal.capture(&nested("t2", Value::Null), 0, 1), None);
        assert!(journal.capture(&nested("t2", json!(0)), 0, 1).is_some());
        journal.promote()?;
        assert_eq!(journal.log.snapshot().after(0).map(<[_]>::len), Some(5));
        Ok(())
    }
}
