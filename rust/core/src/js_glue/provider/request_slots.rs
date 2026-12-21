use super::Js;
use serde_json::{Value, json};

// Adapter policy passes these references back verbatim and never compares
// them. Repeated values may occupy separate slots with identical JS identity.
pub(super) struct Slots<J: Js> {
    js: J,
    values: Vec<J::Value>,
}
impl<J: Js> Slots<J> {
    pub(super) fn new(js: J) -> Self {
        Self {
            js,
            values: Vec::with_capacity(6),
        }
    }
    pub(super) fn get(&self, id: &Value) -> J::Value {
        id.as_u64()
            .and_then(|id| usize::try_from(id).ok())
            .and_then(|i| self.values.get(i))
            .cloned()
            .unwrap_or_else(|| self.js.undefined())
    }
    pub(super) fn put(&mut self, value: J::Value) -> Value {
        let id = self.values.len();
        self.values.push(value);
        json!(id)
    }
    pub(super) fn optional(&mut self, value: J::Value) -> Value {
        if self.js.is_undefined(&value) {
            Value::Null
        } else {
            self.put(value)
        }
    }
}
