//! Admission and publication rules for live managed team capabilities.
use super::{Fault, Value, decode, json};
use crate::run_engine::team_decisions as decision;

pub(super) fn dispatch(op: &str, f: &Value) -> Result<Value, Fault> {
    let action = match op {
        "teamPortFacadeLeadWake" => {
            if f["running"] == true || f["aborted"] == true {
                "skip"
            } else {
                "run"
            }
        }
        "teamPortFacadeCleanup" => {
            if f["aborted"] == true {
                "close"
            } else {
                "throw"
            }
        }
        "teamPortFacadeWake" => decision::member_wake(decode(f)?),
        "teamPortFacadeTicket" => decision::host_wait(decode(f)?),
        "teamPortFacadeDelivery" => decision::delivery_lease(decode(f)?),
        "teamPortFacadeReply" => decision::publish_delivery(decode(f)?),
        "teamPortFacadeClose" => match decode::<[bool; 2]>(f)? {
            [_, true] => "retired",
            [true, false] => "cancel",
            _ => "close",
        },
        "teamPortFacadeStop" => match f["reason"].as_str() {
            None if f.get("reason").is_none() => "host",
            Some(reason @ ("host" | "run-ended" | "aborted")) => reason,
            _ => return Err(Fault::new("TypeError", "invalid host progress stop reason")),
        },
        "teamPortFacadeDetach" => match decode::<[bool; 2]>(f)? {
            [true, true] => "reuse",
            _ => "unlink",
        },
        "teamPortFacadeError" => return lookup_error(f),
        "teamPortFacadeObserverFailure" => "continue",
        _ => return capability(op, f),
    };
    Ok(json!(action))
}

fn capability(op: &str, f: &Value) -> Result<Value, Fault> {
    let action = match op {
        "teamPortFacadeMode" => {
            if f == true {
                "parallel"
            } else {
                "exclusive"
            }
        }
        "teamPortFacadeGrant" => {
            let reporting = f["access"] == "reporting";
            let full = f.get("access").is_none() || f["access"] == "full";
            return Ok(json!({"reporting":reporting,"full":full}));
        }
        "teamPortFacadeAttached" => {
            if f["member"] != 0 && f["attached"] != true {
                return Err(Fault::new("Error", "Team member is closed"));
            }
            "invoke"
        }
        "teamPortFacadePeer" => return peer(f),
        "teamPortFacadeTimeline" => return timeline(f),
        "teamPortFacadeCatalog" => return catalog(f),
        "teamPortFacadeResolve" => match f["operation"].as_str() {
            Some("mode") if f["application"] == true => "application",
            Some("mode") if f["concurrent"] == true => "parallel",
            Some("mode") => "exclusive",
            Some("get") if f["application"] == true => "application",
            Some("get") => "control",
            _ => return Ok(json!(f["application"] == true || f["control"] == true)),
        },
        _ => return roster(op, f),
    };
    Ok(json!(action))
}

fn roster(op: &str, f: &Value) -> Result<Value, Fault> {
    let action = match op {
        "teamPortFacadeAddress" => {
            if f["name"] == f["lead"] {
                "lead"
            } else {
                "worker"
            }
        }
        "teamPortFacadeInstructions" => match decode::<[bool; 2]>(f)? {
            [true, _] => "lead",
            [_, true] => "peer",
            _ => "worker",
        },
        "teamPortFacadeRebind" => {
            return Ok(json!(
                f.as_array()
                    .into_iter()
                    .flatten()
                    .filter(|row| row[1] == true)
                    .map(|row| &row[0])
                    .collect::<Vec<_>>()
            ));
        }
        "teamPortFacadeIdle" => {
            if f == true || f.as_array().is_some_and(|rows| rows.iter().all(|row| row == true)) {
                "done"
            } else {
                "wait"
            }
        }
        _ => return Err(Fault::new("TypeError", "Unknown managed team command")),
    };
    Ok(json!(action))
}

fn lookup_error(f: &Value) -> Result<Value, Fault> {
    let (op, name): (&str, &str) = decode(f)?;
    let message = match op {
        "running" => format!("cannot remove running managed worker '{name}'"),
        "attached" => format!("unknown local A2A member '{name}'"),
        "member" => format!("unknown A2A member '{name}'"),
        _ => format!("unknown managed worker '{name}'"),
    };
    Err(Fault::new("Error", message))
}

fn peer(f: &Value) -> Result<Value, Fault> {
    if f["closing"] == true {
        return Err(Fault::new("Error", "linked agent is no longer attached"));
    }
    match f["operation"].as_str() {
        Some("unlink") if f["pending"] != 0 => {
            let name = f["name"].as_str().unwrap_or_default();
            Err(Fault::new(
                "Error",
                format!("cannot unlink running A2A member '{name}'"),
            ))
        }
        Some("unlink") => Ok(Value::Null),
        Some("detach") => Ok(json!(f["kind"] == "attached")),
        Some("link") => {
            crate::team::validation::validate(&json!({
                "kind":"name", "label":"A2A member name", "value":f.get("name")
            }))?;
            if f.get("send") != Some(&Value::Bool(true)) {
                return Err(Fault::new("TypeError", "linked agent transport must implement send()"));
            }
            Ok(Value::Null)
        }
        _ => {
            let tools = match &f["tools"] {
                v if v == false => "disabled",
                v if v == "reporting" => "reporting",
                _ => "full",
            };
            let name = f.get("name").filter(|v| !v.is_null()).unwrap_or(&f["id"]);
            Ok(json!({"name":name,"tools":tools,"lead":f["role"]=="lead"}))
        }
    }
}

fn timeline(f: &Value) -> Result<Value, Fault> {
    let (opened, now, sequence): (f64, f64, u64) = decode(&f["clock"])?;
    let elapsed = (now - opened).max(0.);
    if f["reject"] == true {
        let member = f["name"].as_str().map_or_else(
            || "<unresolved>".to_owned(),
            |s| {
                let units = crate::js_json_utf16::units(s);
                crate::js_json_utf16::from_units(units.into_iter().take(128))
            },
        );
        return Ok(json!({"member":member,"elapsedMs":elapsed,"next":sequence+1}));
    }
    let sequence = f["next"].as_u64().map_or(sequence, |n| n.saturating_sub(1));
    Ok(json!({"elapsedMs":elapsed,"sequence":sequence}))
}

fn catalog(f: &Value) -> Result<Value, Fault> {
    let (allowed, names): (Vec<&str>, Vec<&str>) = decode(f)?;
    Ok(json!(
        names
            .iter()
            .enumerate()
            .filter_map(|(index, name)| allowed.contains(name).then_some(index))
            .collect::<Vec<_>>()
    ))
}
