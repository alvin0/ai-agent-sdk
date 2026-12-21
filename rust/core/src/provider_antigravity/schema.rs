use crate::provider_http::policy::Fault;
use serde_json::{Map, Value};

fn invalid(reason: &str) -> Fault {
    Fault::model("INVALID_REQUEST", format!("Antigravity response schema: {reason}"))
}

fn object(value: &Value) -> Result<&Map<String, Value>, Fault> {
    value.as_object().ok_or_else(|| invalid("expected a schema object"))
}

pub(super) fn expand_root(input: &Value) -> Result<Value, Fault> {
    let empty = Map::new();
    let definitions = input
        .get("$defs")
        .filter(|defs| !defs.is_null())
        .map(object)
        .transpose()?
        .unwrap_or(&empty);
    expand(input, definitions, &mut 0, 0)
}

fn definition_key(reference: &Value) -> Result<String, Fault> {
    let error = || invalid("only references to root $defs are supported");
    let mut encoded = reference
        .as_str()
        .and_then(|value| value.strip_prefix("#/$defs/"))
        .filter(|value| !value.is_empty())
        .ok_or_else(error)?
        .chars();
    let mut key = String::new();
    while let Some(ch) = encoded.next() {
        match ch {
            '/' => return Err(error()),
            '~' => match encoded.next() {
                Some('0') => key.push('~'),
                Some('1') => key.push('/'),
                _ => return Err(error()),
            },
            _ => key.push(ch),
        }
    }
    Ok(key)
}

fn expand(value: &Value, definitions: &Map<String, Value>, nodes: &mut usize, depth: usize) -> Result<Value, Fault> {
    *nodes += 1;
    if *nodes > 2048 || depth > 64 {
        return Err(invalid("reference expansion exceeds supported limits"));
    }
    let schema = object(value)?;
    if depth > 0 && schema.contains_key("$defs") {
        return Err(invalid("nested definition scopes are unsupported"));
    }
    let mut child = |part| expand(part, definitions, nodes, depth + 1);
    if let Some(reference) = schema.get("$ref") {
        if schema.keys().any(|key| key != "$ref" && key != "$defs") {
            return Err(invalid("unsupported $ref sibling"));
        }
        let key = definition_key(reference)?;
        return child(
            definitions
                .get(&key)
                .ok_or_else(|| invalid("unknown local definition"))?,
        );
    }
    let mut result = Map::new();
    for (key, value) in schema {
        let expanded = match key.as_str() {
            "$defs" => continue,
            "properties" => Value::Object(
                object(value)?
                    .iter()
                    .map(|(name, property)| Ok((name.clone(), child(property)?)))
                    .collect::<Result<_, Fault>>()?,
            ),
            "items" => child(value)?,
            "additionalProperties" if !matches!(value, Value::Bool(_) | Value::String(_) | Value::Number(_)) => {
                child(value)?
            }
            "anyOf" if value.is_array() => Value::Array(
                value
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(&mut child)
                    .collect::<Result<_, Fault>>()?,
            ),
            _ => value.clone(),
        };
        result.insert(key.clone(), expanded);
    }
    Ok(Value::Object(result))
}
