//! Decode oversized extension trees without materializing them. Only the known
//! envelope shapes are visited. serde_json validates every raw subtree.
use serde_json::{Map, Value, value::RawValue};
use std::collections::BTreeMap;

type Fields<'a> = BTreeMap<String, &'a RawValue>;

/// Leave the usual frame (including the normal JS key and number writer) alone.
/// On the exceptional path, keep an initial Gemini argument object as its wire
/// text. Later streamed argument fragments still take precedence over it.
pub(in crate::wire) fn parse(
    data: &str,
    fields: &[&str],
    initial: &mut Option<String>,
    keep: impl Fn(Option<&str>, &str, &Value) -> bool,
) -> serde_json::Result<Value> {
    let encoded = super::utf16::encode(data);
    serde_json::from_str(&encoded).or_else(|error| {
        if !depth(&error) {
            return Err(error);
        }
        let raw: Fields<'_> = serde_json::from_str(&encoded)?;
        let kind = raw
            .get("type")
            .or_else(|| raw.get("event_type"))
            .and_then(|s| serde_json::from_str::<String>(s.get()).ok());
        let replay = |key: &str, value: &Value| keep(kind.as_deref(), key, value);
        let mut event = Map::new();
        for (key, value) in raw {
            if fields.contains(&key.as_str()) {
                let field = match key.as_str() {
                    "step" => step(value, initial, &replay)?,
                    _ => nested(&key, value, &replay)?,
                };
                event.insert(key, field);
            }
        }
        Ok(Value::Object(event))
    })
}

fn depth(e: &serde_json::Error) -> bool {
    e.to_string().starts_with("recursion limit exceeded")
}

type Replay<'a> = dyn Fn(&str, &Value) -> bool + 'a;

fn step(raw: &RawValue, initial: &mut Option<String>, replay: &Replay<'_>) -> serde_json::Result<Value> {
    if !raw.get().starts_with('{') {
        return serde_json::from_str(raw.get());
    }
    let mut fields: Fields<'_> = serde_json::from_str(raw.get())?;
    let args = fields.remove("arguments");
    let mut step = project(fields, "step", replay)?;
    if let Some(source) = args.filter(|value| value.get().starts_with('{')) {
        match serde_json::from_str(source.get()) {
            Ok(value) => {
                step.insert("arguments".into(), value);
            }
            Err(error) if depth(&error) => *initial = Some(source.get().to_owned()),
            Err(error) => return Err(error),
        }
    }
    Ok(Value::Object(step))
}

// The exceptional path descends only along the envelope of a known event.
// Even repeated unknown keys cannot extend the maximum call depth.
fn nested(key: &str, raw: &RawValue, replay: &Replay<'_>) -> serde_json::Result<Value> {
    match serde_json::from_str(raw.get()) {
        Err(error) if depth(&error) && raw.get().starts_with('[') => {
            let items: Vec<&RawValue> = serde_json::from_str(raw.get())?;
            items
                .into_iter()
                .map(|item| object(key, item, replay))
                .collect::<serde_json::Result<Vec<_>>>()
                .map(Value::Array)
        }
        Err(error) if depth(&error) => object(key, raw, replay),
        other => other,
    }
}

fn object(key: &str, raw: &RawValue, replay: &Replay<'_>) -> serde_json::Result<Value> {
    if !raw.get().starts_with('{') {
        return serde_json::from_str(raw.get());
    }
    let fields: Fields<'_> = serde_json::from_str(raw.get())?;
    let value = Value::Object(project(fields, key, replay)?);
    // A native block or citation is replayed verbatim. Re-read that object
    // as a whole or reject the event. Never leak a partial provider state.
    if replay(key, &value) {
        serde_json::from_str(raw.get())
    } else {
        Ok(value)
    }
}

fn child(parent: &str, name: &str) -> bool {
    match parent {
        "choices" => name == "delta",
        "delta" => matches!(name, "tool_calls" | "annotations" | "citation" | "content"),
        "tool_calls" => name == "function",
        "step" => matches!(name, "content" | "summary"),
        "item" => name == "content",
        "content" | "summary" => name == "annotations",
        "response" | "interaction" | "message" => matches!(name, "usage" | "incomplete_details" | "error"),
        "usage" => matches!(
            name,
            "input_tokens_details" | "output_tokens_details" | "prompt_tokens_details" | "completion_tokens_details"
        ),
        _ => false,
    }
}

fn project(fields: Fields<'_>, parent: &str, replay: &Replay<'_>) -> serde_json::Result<Map<String, Value>> {
    let mut object = Map::new();
    for (key, raw) in fields {
        let value = if child(parent, &key) {
            nested(&key, raw, replay)?
        } else {
            match serde_json::from_str(raw.get()) {
                Err(error) if depth(&error) => continue,
                other => other?,
            }
        };
        object.insert(key, value);
    }
    Ok(object)
}
#[cfg(test)]
mod tests {
    use super::parse;
    #[test]
    fn extensions_must_be_complete_json() {
        let tree = format!("{}0{}", "[".repeat(100_000), "]".repeat(100_000));
        let event = format!(r#"{{"extra":{tree},"type":"ok"}}"#);
        let read = |input: &str| parse(input, &["type"], &mut None, |_, _, _| false);
        assert!(read(&event).is_ok());
        assert!(read(&event.replace('0', "bad")).is_err());
        assert!(read(&format!("{event} garbage")).is_err());
    }
}
