use super::*;

pub(super) fn call(op: &str, input: &Value, host: &mut Effect<'_>) -> Reply {
    let member = crate::js_json_utf16::from_units(
        crate::js_json_utf16::units(input.get("member").and_then(Value::as_str).unwrap_or("<unresolved>"))
            .into_iter()
            .take(128),
    );
    let reason = text(input, "reason");
    let code = text(input, "code");
    match op {
        "spawn.requested" => host(
            "emit",
            json!({"kind":"spawn-requested","member":member,"context":input.get("context")}),
        ),
        "spawn.capacity" => {
            budget(input, host)?;
            reject(&member, "capacity", "TEAM_WORKER_LIMIT", host)
        }
        "spawn.rejected" => reject(&member, reason, code, host),
        "spawn.rejectedBatch" => {
            if matches!(reason, "capacity" | "duplicate") {
                let context = host("context", NIL).unwrap_or_else(|_| json!("fresh"));
                host(
                    "emit",
                    json!({"kind":"spawn-requested","member":member,"context":context}),
                )?;
            }
            if reason == "capacity" {
                budget(input, host)?;
            }
            reject(&member, reason, code, host)
        }
        "spawn.invalid" => {
            for name in array(field(input, "names")) {
                let name = name.as_str().unwrap_or("<unresolved>");
                let reason = if flag(host, "aborted", NIL)? {
                    "aborted"
                } else {
                    "invalid"
                };
                let code = if flag(host, "aborted", NIL)? {
                    "TEAM_SPAWN_ABORTED"
                } else {
                    "TEAM_SPAWN_INVALID"
                };
                let name = crate::js_json_utf16::from_units(crate::js_json_utf16::units(name).into_iter().take(128));
                reject(&name, reason, code, host)?;
            }
            Ok(NIL)
        }
        "spawn.failed" => {
            reject(&member, "setup", "TEAM_SPAWN_SETUP_FAILED", host)?;
            host(
                "emit",
                json!({"kind":"spawn-failed","member":member,"reason":"setup","code":"TEAM_SPAWN_SETUP_FAILED"}),
            )
        }
        _ => Err(error("Unknown spawn observation operation")),
    }
}

fn reject(member: &str, reason: &str, code: &str, host: &mut Effect<'_>) -> Reply {
    let capacity = host("capacity", NIL)?;
    let mut event = json!({"kind":"spawn-rejected","member":member,"reason":reason,"code":code});
    if let (Some(event), Value::Object(capacity)) = (event.as_object_mut(), capacity) {
        event.extend(capacity);
    }
    host("emit", event)
}

fn budget(input: &Value, host: &mut Effect<'_>) -> Reply {
    let capacity = host("capacity", NIL)?;
    host(
        "emit",
        json!({"kind":"budget","member":field(input,"lead"),"budget":"workers",
        "action":"exhausted","limit":field(&capacity,"limit")}),
    )
}
