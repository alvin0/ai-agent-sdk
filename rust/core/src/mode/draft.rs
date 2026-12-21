use crate::{
    agent_mode::answer::marker,
    io::bridge::policy::{Effect, Fault},
};
use serde_json::{Value, json};

pub fn reconcile(host: &mut Effect<'_>) -> Result<Value, Fault> {
    let text = units(host("text", Value::Null)?);
    if marker::check(&text, 1) {
        return exact(host);
    }
    let latest = units(host("text", Value::Null)?);
    if marker::check(&latest, 2) {
        return Ok(json!("strip"));
    }
    let reply = fact(host, "markerReply")?;
    let cut = if reply { true } else { fact(host, "markerCut")? };
    if !cut || !fact(host, "markerCut")? || marker::check(&text, 5) {
        return Ok(Value::Null);
    }
    let latest = units(host("text", Value::Null)?);
    Ok(if marker::check(&latest, 0) {
        json!("draft")
    } else {
        Value::Null
    })
}

fn units(value: Value) -> Vec<u16> {
    value.as_str().unwrap_or_default().encode_utf16().collect()
}

fn exact(host: &mut Effect<'_>) -> Result<Value, Fault> {
    if fact(host, "hasResolved")? {
        return Ok(json!("resolved"));
    }
    fallback(host)
}

pub fn fallback(host: &mut Effect<'_>) -> Result<Value, Fault> {
    Ok(
        if fact(host, "hasCompletion")? && (fact(host, "markerReply")? || fact(host, "markerCut")?) {
            json!("draft")
        } else {
            json!("empty")
        },
    )
}

pub fn invalidate(host: &mut Effect<'_>) -> Result<Value, Fault> {
    if fact(host, "hasCompletion")? && fact(host, "completionChanged")? {
        host("clearCompletion", Value::Null)?;
    }
    if fact(host, "hasDraft")? && fact(host, "draftChanged")? {
        host("clearDraft", Value::Null)?;
    }
    Ok(Value::Null)
}

fn fact(host: &mut Effect<'_>, name: &str) -> Result<bool, Fault> {
    Ok(host(name, Value::Null)? == true)
}
