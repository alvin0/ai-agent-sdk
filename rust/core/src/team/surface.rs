use super::{observation::Observation, progress_state::Progress, surface_model::Model};
use crate::io::bridge::policy::{Effect, Fault, binding};
use serde_json::Value;
use std::cell::RefCell;

#[derive(Default)]
pub struct TeamSurface {
    observation: RefCell<Observation>,
    progress: RefCell<Progress>,
    model: RefCell<Model>,
}

impl TeamSurface {
    pub fn call(&self, operation: &str, input: &Value, host: &mut Effect<'_>) -> Result<Value, Fault> {
        if let Some(op) = operation.strip_prefix("observation.") {
            Observation::call(&self.observation, op, input, host)
        } else if let Some(op) = operation.strip_prefix("progress.") {
            Progress::call(&self.progress, op, input, host)
        } else {
            Model::call(&self.model, operation, input, host)
        }
    }

    pub fn binding(
        &self,
        operation: &str,
        input: &str,
        effect: impl FnMut(&str, String) -> Result<String, String>,
    ) -> serde_json::Result<String> {
        binding(input, |input, host| self.call(operation, input, host), effect)
    }
}

pub(super) fn text<'a>(input: &'a Value, key: &str) -> &'a str {
    input.get(key).and_then(Value::as_str).unwrap_or_default()
}

pub(super) fn number(input: &Value, key: &str) -> f64 {
    input.get(key).and_then(Value::as_f64).unwrap_or_default()
}

pub(super) fn yes(input: &Value, key: &str) -> bool {
    input.get(key) == Some(&Value::Bool(true))
}

pub(super) fn array(input: &Value) -> &[Value] {
    input.as_array().map_or(&[], Vec::as_slice)
}

pub(super) fn flag(host: &mut Effect<'_>, effect: &str, payload: Value) -> Result<bool, Fault> {
    Ok(host(effect, payload)?.as_bool().unwrap_or_default())
}

pub(super) fn set(value: &mut Value, key: &str, field: Value) {
    if let Some(object) = value.as_object_mut() {
        object.insert(key.to_owned(), field);
    }
}

pub(super) fn field<'a>(value: &'a Value, key: &str) -> &'a Value {
    value.get(key).unwrap_or(&Value::Null)
}
