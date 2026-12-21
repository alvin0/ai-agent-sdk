use super::*;

pub(super) fn parse(op: &str, input: &Value, host: &mut Effect<'_>) -> Reply {
    let (label, allowed, unknown): (_, &[&str], _) = match op {
        "args.spawn" => (
            "spawn_agent arguments",
            &["name", "task", "specialty", "context", "role", "dependsOn", "writes"],
            "spawn_agent arguments contain unknown fields",
        ),
        "args.close" => (
            "close_agent arguments",
            &["name", "cancelRunning"],
            "close_agent arguments contain unknown fields",
        ),
        "args.progress" => ("progress_updates", &[], ""),
        _ => return Err(error("Unknown managed tool arguments")),
    };
    if input != true {
        return Err(type_error(format!("{label} must be an object")));
    }
    if !allowed.is_empty()
        && array(&host("keys", NIL)?)
            .iter()
            .any(|key| !allowed.contains(&key.as_str().unwrap_or_default()))
    {
        return Err(type_error(unknown));
    }
    match op {
        "args.spawn" => spawn(host),
        "args.close" => close(host),
        _ => progress(host),
    }
}

fn type_error(message: impl Into<String>) -> Fault {
    Fault::new("TypeError", message)
}
fn read(host: &mut Effect<'_>, key: &str) -> Reply {
    host("field", json!(key))
}
fn value(input: &Value) -> &Value {
    field(input, "value")
}

fn spawn(host: &mut Effect<'_>) -> Reply {
    let task = tools::validate("text", "worker task", value(&read(host, "task")?))?;
    let mut result = json!({"task":task});
    for (key, kind, label) in [
        ("name", "name", "managed agent name"),
        ("specialty", "text", "worker specialty"),
        ("context", "context", ""),
        ("role", "text", "worker role"),
        ("dependsOn", "array", "dependsOn"),
        ("writes", "array", "writes"),
    ] {
        let raw = read(host, key)?;
        if !yes(&raw, "defined") {
            continue;
        }
        let raw = value(&raw);
        let checked = if kind == "array" {
            let entries = raw
                .as_array()
                .ok_or_else(|| type_error(format!("{label} must be an array of strings")))?;
            let label = format!("{label} entry");
            let result = entries
                .iter()
                .map(|entry| tools::validate("text", &label, entry))
                .collect::<Result<Vec<_>, _>>()?;
            json!(result)
        } else {
            tools::validate(kind, label, raw)?;
            raw.clone()
        };
        set(&mut result, key, checked);
    }
    Ok(result)
}

fn close(host: &mut Effect<'_>) -> Reply {
    let raw = read(host, "cancelRunning")?;
    if yes(&raw, "defined") && !value(&raw).is_boolean() {
        return Err(type_error("close_agent cancelRunning must be a boolean"));
    }
    let name = tools::validate("name", "managed agent name", value(&read(host, "name")?))?;
    Ok(json!({"name":name,"cancelRunning":value(&raw) == true}))
}

fn progress(host: &mut Effect<'_>) -> Reply {
    let stop = read(host, "stop")?;
    if yes(&stop, "defined") && !value(&stop).is_boolean() {
        return Err(type_error("stop must be boolean"));
    }
    if value(&stop) == true {
        return Ok(json!({"stop":true}));
    }
    let interval = read(host, "interval_ms")?;
    let interval = value(&interval)
        .as_u64()
        .filter(|n| (1..=9_007_199_254_740_991).contains(n))
        .ok_or_else(|| type_error("interval_ms must be a positive safe integer"))?;
    let targets = read(host, "targets")?;
    let mut request = json!({"interval_ms":interval});
    if yes(&targets, "defined") {
        let names = array(value(&targets));
        if names.is_empty() || names.iter().any(|name| tools::validate("text", "name", name).is_err()) {
            return Err(type_error("targets must be a nonempty array of worker names"));
        }
        set(&mut request, "targets", value(&targets).clone());
    }
    Ok(request)
}
