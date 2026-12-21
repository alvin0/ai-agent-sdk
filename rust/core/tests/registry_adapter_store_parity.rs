use ai_agent_sdk_core::registry_topology::{RegistryAdapterSlots, RegistrySlots};
use serde_json::{Value, json};
use std::{collections::HashMap, error::Error};

#[test]
fn replays_recorded_adapter_store_operations() -> Result<(), Box<dyn Error>> {
    let actions: Vec<Value> = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/runtime/registry-adapter-store.json"
    ))?;
    assert!(!actions.is_empty());
    let mut slots = RegistrySlots::default();
    let mut keys = HashMap::new();
    let mut registrations = HashMap::new();
    for action in &actions {
        let route = action.get("route").and_then(Value::as_str).unwrap_or_default();
        let token = keys.get(route).copied().unwrap_or_default();
        let result = match action.get("op").and_then(Value::as_str).unwrap_or_default() {
            "get" => Some(json!(registrations.get(&slots.topology.get(token)))),
            "has" => Some(json!(slots.topology.get(token) != 0)),
            "values" => Some(json!(
                slots
                    .topology
                    .ordered()
                    .map(|id| registrations.get(&id))
                    .collect::<Vec<_>>()
            )),
            "delete" => {
                keys.remove(route);
                registrations.remove(&slots.topology.remove(token, 0));
                None
            }
            "set" => {
                let value = action
                    .get("id")
                    .and_then(Value::as_str)
                    .ok_or("registration ID missing")?;
                let (key, id) = slots
                    .reserve((token != 0).then_some(token))
                    .ok_or("registry tokens exhausted")?;
                keys.insert(route, key);
                registrations.remove(&slots.topology.set(key, id));
                registrations.insert(id, value);
                None
            }
            _ => return Err("unknown registry fixture operation".into()),
        };
        assert_eq!(result.as_ref(), action.get("result"), "{action}");
    }
    Ok(())
}

#[test]
fn replays_recorded_adapter_store_operations_by_name() -> Result<(), Box<dyn Error>> {
    let actions: Vec<Value> = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/runtime/registry-adapter-store.json"
    ))?;
    assert!(!actions.is_empty());
    let mut slots = RegistryAdapterSlots::default();
    let mut registrations = HashMap::new();
    for action in &actions {
        let route = action.get("route").and_then(Value::as_str).unwrap_or_default();
        let result = match action.get("op").and_then(Value::as_str).unwrap_or_default() {
            "get" => Some(json!(registrations.get(&slots.get(route)))),
            "has" => Some(json!(slots.get(route) != 0)),
            "values" => Some(json!(
                slots.ordered().map(|id| registrations.get(&id)).collect::<Vec<_>>()
            )),
            "delete" => {
                registrations.remove(&slots.remove(route));
                None
            }
            "set" => {
                let value = action
                    .get("id")
                    .and_then(Value::as_str)
                    .ok_or("registration ID missing")?;
                let [id, previous] = slots.set(route.to_owned()).ok_or("registry tokens exhausted")?;
                registrations.remove(&previous);
                registrations.insert(id, value);
                None
            }
            _ => return Err("unknown registry fixture operation".into()),
        };
        assert_eq!(result.as_ref(), action.get("result"), "{action}");
    }
    Ok(())
}
