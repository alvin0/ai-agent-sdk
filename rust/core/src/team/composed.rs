use crate::io::bridge::policy::{Effect, Fault};
use serde_json::{Value, json};

pub(super) fn connect(host: &mut Effect<'_>) -> Result<Value, Fault> {
    let count = host("members", Value::Null)?
        .as_u64()
        .filter(|count| *count > 0)
        .ok_or_else(|| Fault::new("TypeError", "defined agent team requires at least one member"))?;
    let mut leads = 0;
    for index in 0..count {
        leads += u32::from(host("lead", json!(index))? == true);
    }
    if leads > 1 {
        return Err(Fault::new("TypeError", "defined agent team can have only one lead"));
    }
    host("team", Value::Null)?;
    let mut attached = Vec::new();
    for index in 0..count {
        match attach(host, index, leads == 1) {
            Ok(name) => attached.push(name),
            Err(error) => {
                detach(host, attached)?;
                return Err(error);
            }
        }
    }
    Ok(Value::Null)
}

fn detach(host: &mut Effect<'_>, attached: Vec<Value>) -> Result<(), Fault> {
    for name in attached.into_iter().rev() {
        host("detach", name)?;
    }
    Ok(())
}

fn attach(host: &mut Effect<'_>, index: u64, has_lead: bool) -> Result<Value, Fault> {
    let identity = host("identity", json!(index))?;
    let name = super::board::field(&identity, "name");
    let mut role = super::board::field(&identity, "role").clone();
    if role.is_null() && has_lead {
        role = json!("peer");
    }
    host("attach", json!({ "index": index, "name": name, "role": role }))?;
    Ok(name.clone())
}

pub(super) fn unknown_member(name: &Value) -> Fault {
    let name = name.as_str().unwrap_or_default();
    Fault::new("Error", format!("unknown defined team member '{name}'"))
}
