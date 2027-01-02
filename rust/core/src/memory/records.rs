//! Durable memory transactions. Records remain in opaque host slots while Rust orders admission.
pub(crate) mod prompt;
pub(crate) mod validation;

use crate::{
    io::bridge::policy::{Effect, Fault},
    js_json_utf16::text_size,
    provider_http::policy::js_trim,
};
use serde_json::{Value, json};
use validation::{
    capacity, content_fault, id_fault, seed, selected_content, selected_id, selected_kind, text, timestamp,
};

const OBJECTIVE: &str = prompt::ORIGINAL;
const EMPTY_OBJECTIVE: &str = "[The original request contained non-text input.]";

pub fn dispatch(operation: &str, limits: &Value, host: &mut Effect<'_>) -> Result<Value, Fault> {
    match operation {
        "memoryRecord" => store(limits, true, host),
        "memoryRestore" => restore(limits, host),
        "memorySnapshotAdmission" => snapshot_admission(host),
        "memoryForget" => forget(limits, host),
        "memorySeedValidate" => seed(host).map(|()| Value::Null),
        "memoryCaptureObjective" => capture(limits, host),
        "memoryRewriteObjective" => rewrite(limits, host),
        _ => Err(Fault::new("TypeError", "Unknown memory record operation")),
    }
}

fn store(limits: &Value, explicit: bool, host: &mut Effect<'_>) -> Result<Value, Fault> {
    seed(host)?;
    let requested = host("selectedId", Value::Null)?;
    let generated = if requested.is_null() {
        host("nextId", Value::Null)?
    } else {
        Value::Null
    };
    let id = if let Some(number) = generated.as_f64() {
        json!(format!("memory-{number}"))
    } else {
        requested.clone()
    };
    let content = host("trimContent", Value::Null)?;
    let width = json!(text_size(text(&content)).0);
    let revision = host("revision", Value::Null)?;
    let before = host("lookup", id.clone())?;
    let mut checked = check((limits, &id), &before, &width, host)?;
    let at = host("now", Value::Null)?;
    let kind = host("readSelectedKind", Value::Null)?;
    host(
        "freeze",
        json!({
            "id": id, "content": content, "createdAt": before.get("createdAt").unwrap_or(&at), "updatedAt": at,
        }),
    )?;
    let issued = host("revision", Value::Null)?;
    if issued != revision {
        checked = recheck(limits, &id, &width, host)?;
    }
    selected_content(&content)?;
    if generated.is_null() {
        selected_id(&requested)?;
    }
    selected_kind(&kind, host)?;
    if host("revision", Value::Null)? != issued {
        checked = recheck(limits, &id, &width, host)?;
    }
    let (existing, size) = checked;
    host(
        "commit",
        json!([existing, size, if generated.is_null() { &id } else { &generated }]),
    )?;
    if explicit && id.as_str() == Some(OBJECTIVE) {
        host("explicit", json!(kind.as_str() == Some("objective")))?;
    }
    Ok(Value::Null)
}

fn check(
    limits_and_id: (&Value, &Value),
    before: &Value,
    width: &Value,
    host: &mut Effect<'_>,
) -> Result<(bool, f64), Fault> {
    let (limits, id) = limits_and_id;
    let prior = before.get("width").cloned().unwrap_or(json!(-1));
    let size = host("capacity", json!([prior, width]))?.as_f64().unwrap_or(f64::NAN);
    capacity(size, limits, id, false)?;
    Ok((!before.is_null(), size))
}

fn recheck(limits: &Value, id: &Value, width: &Value, host: &mut Effect<'_>) -> Result<(bool, f64), Fault> {
    let current = host("lookup", id.clone())?;
    check((limits, id), &current, width, host)
}

fn snapshot_admission(host: &mut Effect<'_>) -> Result<Value, Fault> {
    if host("object", Value::Null)? != true
        || host("version", Value::Null)?.as_f64() != Some(f64::from(prompt::VERSION))
        || host("items", Value::Null)? != true
        || (host("markerPresent", Value::Null)? == true && host("markerTrue", Value::Null)? != true)
    {
        return Err(Fault::new("TypeError", "unsupported agent memory snapshot"));
    }
    if host("marker", Value::Null)? == true && host("declaresObjective", Value::Null)? != true {
        return Err(explicit_fault());
    }
    Ok(Value::Null)
}

fn restore(limits: &Value, host: &mut Effect<'_>) -> Result<Value, Fault> {
    let max = limits.get("maxItems").and_then(Value::as_f64).unwrap_or_default();
    if host("length", Value::Null)?.as_f64().is_some_and(|length| length > max) {
        return Err(Fault::new(
            "RangeError",
            format!("agent memory snapshot exceeds the {max}-item limit"),
        ));
    }
    while host("next", Value::Null)? == true {
        restore_item(limits, host)?;
    }
    let explicit = host("marker", Value::Null)? == true;
    if explicit {
        let objective = host("lookup", json!(OBJECTIVE))?;
        if !prompt::declares_objective(Some(OBJECTIVE), || {
            Ok::<_, Fault>(objective.get("kind").and_then(Value::as_str) == Some("objective"))
        })? {
            return Err(explicit_fault());
        }
    }
    host("explicit", json!(explicit))
}

fn restore_item(limits: &Value, host: &mut Effect<'_>) -> Result<(), Fault> {
    seed(host)?;
    let created = host("createdAt", Value::Null)?;
    timestamp(&created, host)?;
    let updated = host("updatedAt", Value::Null)?;
    timestamp(&updated, host)?;
    let id = host("selectedId", Value::Null)?;
    if host("lookup", id.clone())?.is_object() {
        let alias = host("idDisplay", Value::Null)?;
        return capacity(-1.0, limits, &alias, true);
    }
    if !id.is_string() {
        return Err(id_fault());
    }
    let content = host("content", Value::Null)?;
    if !content.is_string() {
        return Err(content_fault());
    }
    let width = text_size(text(&content)).0;
    let status = host("restoreCapacity", json!([width, id]))?
        .as_f64()
        .unwrap_or(f64::NAN);
    let alias = if status == -2.0 {
        host("idDisplay", Value::Null)?
    } else {
        id.clone()
    };
    capacity(status, limits, &alias, true)?;
    let kind = host("readSelectedKind", Value::Null)?;
    let actual_created = host("createdAt", Value::Null)?;
    let actual_updated = host("updatedAt", Value::Null)?;
    selected_id(&id)?;
    selected_kind(&kind, host)?;
    selected_content(&content)?;
    if actual_created != created {
        timestamp(&actual_created, host)?;
    }
    if actual_updated != updated {
        timestamp(&actual_updated, host)?;
    }
    host(
        "freeze",
        json!({ "id": id, "content": content, "createdAt": actual_created, "updatedAt": actual_updated }),
    )?;
    host("publishRestored", Value::Null)?;
    Ok(())
}

fn forget(id: &Value, host: &mut Effect<'_>) -> Result<Value, Fault> {
    if host("lookup", id.clone())?.is_null() {
        return Ok(json!(false));
    }
    host("remove", Value::Null)?;
    if id.as_str() == Some(OBJECTIVE) {
        host("explicit", json!(false))?;
    }
    Ok(json!(true))
}

fn capture(limits: &Value, host: &mut Effect<'_>) -> Result<Value, Fault> {
    let kinds = host("kinds", Value::Null)?;
    if kinds
        .as_array()
        .into_iter()
        .flatten()
        .any(|kind| kind.as_str() == Some("objective"))
    {
        return Ok(json!(false));
    }
    let text = objective(host("objectiveText", Value::Null)?);
    write_objective(limits, &text, host)?;
    Ok(json!(true))
}

fn rewrite(limits: &Value, host: &mut Effect<'_>) -> Result<Value, Fault> {
    let captured = host("lookup", json!(OBJECTIVE))?;
    if host("wasExplicit", Value::Null)? == true || captured.get("kind").and_then(Value::as_str) != Some("objective") {
        return Ok(Value::Null);
    }
    let candidate = objective(host("objectiveText", Value::Null)?);
    let before = captured.get("content").unwrap_or(&Value::Null);
    if *before == candidate {
        return Ok(Value::Null);
    }
    loop {
        let original = host("nextOriginal", Value::Null)?;
        if original.is_null() {
            break;
        }
        if objective(original) == *before {
            write_objective(limits, &candidate, host)?;
            break;
        }
    }
    Ok(Value::Null)
}

fn write_objective(limits: &Value, text: &Value, host: &mut Effect<'_>) -> Result<Value, Fault> {
    host(
        "useObjective",
        json!({ "id": OBJECTIVE, "kind": "objective", "content": text }),
    )?;
    store(limits, false, host)
}

fn objective(text: Value) -> Value {
    let value = js_trim(validation::text(&text));
    json!(if value.is_empty() { EMPTY_OBJECTIVE } else { value })
}

fn explicit_fault() -> Fault {
    Fault::new(
        "TypeError",
        "explicitOriginalObjective requires an original-objective memory item",
    )
}
