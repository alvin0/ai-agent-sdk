mod agent;
mod callbacks;
mod catalog;
mod memory;
mod runtime;
mod session;
mod team;

use crate::io::bridge::{PolicyEffect, PolicyResult, policy_fault};
use serde_json::{Value, json};

pub(super) use self::runtime::close;
pub(super) use agent::{
    author as agent_author, bind as agent_bind, clone as agent_clone, provider_options as agent_provider_options,
};
pub(super) use memory::{binding as memory_binding, store as memory_store};
pub(super) use session::{invocation, session};
pub(super) use team::capture as team;

pub(super) use catalog::{options as catalog_options, policy as catalog_policy, route as catalog_route};

type Fields = serde_json::Map<String, Value>;

struct Options<'a, 'b> {
    host: &'a mut PolicyEffect<'b>,
}

fn verify_keys(keys: &Value, allowed: &[&str], message: &str) -> Result<(), Value> {
    if keys.as_array().is_none_or(|keys| {
        keys.iter()
            .any(|key| key.as_str().is_none_or(|key| !allowed.contains(&key)))
    }) {
        return Err(invalid(message));
    }
    Ok(())
}

impl Options<'_, '_> {
    fn keys(&mut self, slot: u64, allowed: &[&str], message: &str) -> Result<(), Value> {
        let keys = self.host("keys", json!(slot))?;
        verify_keys(&keys, allowed, message)
    }

    fn host(&mut self, operation: &str, payload: Value) -> PolicyResult {
        (self.host)(operation, payload)
    }

    fn slot(&mut self, operation: &str, payload: Value) -> Result<u64, Value> {
        self.host(operation, payload)?
            .as_u64()
            .ok_or_else(|| policy_fault("Error", "Invalid composition value reference"))
    }

    fn capture(&mut self, field: &str, slot: u64, receiver: u64) -> Result<u64, Value> {
        self.slot("capture", json!([field, slot, receiver]))
    }

    fn read(&mut self, parent: u64, field: &str, required: bool) -> Result<u64, Value> {
        self.slot("read", json!([parent, field, required]))
    }

    fn value(&mut self, slot: u64) -> PolicyResult {
        self.host("value", json!(slot))
    }

    fn kind(&mut self, slot: u64) -> PolicyResult {
        self.host("type", json!(slot))
    }

    fn record(&mut self, fields: Fields) -> PolicyResult {
        self.host("record", Value::Object(fields))
    }
}

fn put(fields: &mut Fields, key: &str, slot: u64) {
    if slot != 0 {
        fields.insert(key.to_owned(), json!(slot));
    }
}

fn invalid(message: impl Into<String>) -> Value {
    policy_fault("TypeError", message)
}

fn positive(value: &Value, maximum: f64) -> bool {
    value
        .as_f64()
        .is_some_and(|value| (1.0..=maximum).contains(&value) && value.fract() == 0.0)
}

fn absent(input: &Value) -> bool {
    input.get("present") == Some(&Value::Bool(false))
}

pub(super) fn dispatch(operation: &str, input: &Value, effect: &mut PolicyEffect<'_>) -> PolicyResult {
    match operation {
        "agentCallbacks" => callbacks::capture(input, effect),
        "agentProviderOptions" => agent_provider_options(effect),
        "agentAuthor" => agent_author(effect),
        "agentClone" => agent_clone(effect),
        "agentBind" => agent_bind(input, effect),
        "sessionOptions" => session(input, effect),
        "teamOptions" => team(effect),
        "catalogOptions" => catalog_options(input, effect),
        "catalogPolicy" => catalog_policy(effect),
        "catalogRoute" => catalog_route(input),
        "invocationOptions" => invocation(input, effect),
        "runtimeKeys" => runtime::keys(input),
        "runtimeStart" => runtime::start(input),
        "runtimeDelivery" => runtime::delivery(input),
        "runtimeBound" => runtime::bound(input),
        "closeSignal" => close(input, effect),
        "memoryStore" => memory_store(input, effect),
        "memoryBinding" => memory_binding(effect),
        _ => Err(policy_fault("Error", "Unknown Core composition policy")),
    }
}
