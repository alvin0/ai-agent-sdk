//! Validate both member capabilities against the same session rules in one admission.
use super::{Fault, Input, Purpose, Value, json, supports};
use crate::run_engine::{host_plan, team_decisions};

fn member(snapshot: &Value, definition: &Value) -> Result<bool, Fault> {
    let mut input: Input = serde_json::from_value(snapshot.clone()).map_err(|_| invalid())?;
    let root = input.root().ok_or_else(invalid)?;
    if root.get("memory").is_some() || root.get("experimentalPrograms").is_some() || !supports(&input, root)? {
        return Ok(false);
    }
    let Purpose::Member(facts) = &mut input.purpose else {
        return Err(invalid());
    };
    facts.mode = definition["mode"].as_str().unwrap_or_default().to_owned();
    Ok(facts.permits())
}

fn invalid() -> Fault {
    Fault::new("TypeError", "Invalid managed team configuration")
}

fn deadlines(f: &Value) -> Result<Value, Fault> {
    let timeout = f
        .get("closeTimeoutMs")
        .map(|v| crate::leaf::timeout(&json!({"value":v})))
        .transpose()?;
    let queue = f.get("maxQueued").map_or(0., |v| v.as_f64().unwrap_or(f64::NAN));
    let fallback = host_plan::team_close_default(queue);
    if fallback == 0 {
        return Err(Fault::new(
            "TypeError",
            "maxQueued must be an integer between 0 and 1024",
        ));
    }
    crate::team::host_ports::validate_depth(f)?;
    Ok(timeout.unwrap_or_else(|| fallback.into()))
}

pub(super) fn open(f: &Value) -> Result<Value, Fault> {
    let lead = &f["lead"];
    let worker = f.get("worker").filter(|v| !v.is_null()).unwrap_or(lead);
    if f["available"] != true
        || f["registry"] != true
        || !member(&f["leadSession"], lead)?
        || !member(&f["workerSession"], worker)?
    {
        return Err(invalid());
    }
    let lead_name = f.get("leadName").filter(|v| !v.is_null()).unwrap_or(&lead["id"]);
    crate::team::option_rules::lead_name(lead_name)?;
    let timeout = deadlines(f)?;
    let surface = team_decisions::reuse_surface([f["shared"] == true, f["previous"] == true]);
    let enabled = f["progressDisabled"] != true;
    let access = json!({
        "manualLead": f["auto"]==false, "eagerCatalog": f["disclosure"]==false,
        "progress":enabled,"protectedWorkers":f["cancel"]==false,
    });
    let team_id = f
        .get("sharedId")
        .or_else(|| f.get("deliveryId"))
        .filter(|id| !id.is_null());
    Ok(json!({
        "closeTimeoutMs":timeout, "leadName":lead_name, "surface":surface,
        "customDelivery": f["shared"]==true && f["customSend"]==true,
        "customCancel": f["shared"]==true && f["customCancel"]==true,
        "teamId":team_id, "allocateId":team_id.is_none(),
        "limit":f.get("limit").filter(|v| !v.is_null()).cloned().unwrap_or_else(||65536.into()),
        "observers":{
            "lead":if f["teamObserver"]==true {json!(["team","local"])} else {Value::Null},
            "worker":match (f["teamObserver"]==true,f["workerObserver"]==true) {
                (true,true)=>json!(["local","team"]), (true,false)=>json!(["team"]), _=>Value::Null,
            },
            "timeout":f.get("observerMs").cloned().unwrap_or_else(||1000.into())},
        "store":f["memory"]==true || f["board"]==true, "memory":f["memory"],
        "collaboration":f["collaboration"], "access":access, "progress":enabled,
        "mail":if f["surface"]=="legacy" {"message"} else {"send"},
        "lead":0,"delivery":"quiet","followup":"wakeup","emptyCatalog":"[]","emptyView":"[]",
        "hooks":crate::team::host_ports::hook_layers(f["commonHooks"]==true),
        "leadLayers":["options","hooks","registry"],
        "workerTools": if f["workerTools"]==false {json!("disabled")} else {f["workerTools"].clone()},
    }))
}

#[cfg(test)]
mod tests {
    use super::{json, open};

    #[test]
    fn shared_overrides_and_observer_fanout_are_admitted_together() -> Result<(), &'static str> {
        let session = json!({"purpose":{"member":{}},"nodes":[[null,null,{}]]});
        let mut facts = json!({"available":true,"registry":true,"lead":{"mode":"basic","id":"lead"},
            "leadSession":session,"workerSession":session,"shared":true,"customSend":false,"customCancel":true,
            "teamObserver":true,"workerObserver":true});
        for enabled in [true, false] {
            facts
                .as_object_mut()
                .ok_or("missing facts")?
                .insert("teamObserver".into(), enabled.into());
            let plan = &open(&facts).map_err(|_| "valid managed team rejected")?;
            assert_eq!(plan["customDelivery"], false);
            assert_eq!(plan["customCancel"], true);
            let expected = if enabled {
                json!(["local", "team"])
            } else {
                serde_json::Value::Null
            };
            assert_eq!(plan.pointer("/observers/worker"), Some(&expected));
        }
        Ok(())
    }
}
