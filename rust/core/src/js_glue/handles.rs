use super::{Js, JsResult};
use serde_json::{Value, json};

pub(super) struct Handles<J: Js> {
    js: J,
    identities: Option<J::Value>,
    values: Vec<J::Value>,
}

impl<J: Js> Handles<J> {
    pub(super) fn new(js: J) -> JsResult<J, Self> {
        let mut values = Vec::new();
        values
            .try_reserve(4)
            .map_err(|_| js.error("RangeError", "Handle table exhausted"))?;
        Ok(Self {
            js,
            identities: None,
            values,
        })
    }

    pub(super) fn get(&self, id: &Value) -> J::Value {
        id.as_u64()
            .and_then(|id| usize::try_from(id).ok())
            .and_then(|id| self.values.get(id))
            .cloned()
            .unwrap_or_else(|| self.js.undefined())
    }

    pub(super) fn put(&mut self, value: J::Value) -> JsResult<J, Value> {
        let js = self.js;
        let id = self.values.len();
        // Most effect packets contain only a receiver and a few opaque
        // references. Index those in the Rust register bank. Promote once
        // to Map for larger graphs so scans stay bounded. Preserve Map's
        // NaN behavior and the codec's separate slots for negative zero.
        let number = js.numeric(&value);
        if !negative_zero(number) {
            let slot = u32::try_from(id).map_err(|_| js.error("RangeError", "Handle table exhausted"))?;
            let prior = if self.identities.is_none() && id < 8 {
                self.position(&value, number).map(|index| json!(index))
            } else {
                self.index_slot(slot, &value)?.map(|index| json!(index))
            };
            if let Some(prior) = prior {
                return Ok(prior);
            }
        }
        self.values.push(value);
        Ok(json!(id))
    }

    fn position(&self, value: &J::Value, number: Option<f64>) -> Option<usize> {
        self.values.iter().position(|old| {
            if number.is_some_and(f64::is_nan) {
                self.js.numeric(old).is_some_and(f64::is_nan)
            } else {
                self.js.equal(value, old) && !(number == Some(0.0) && negative_zero(self.js.numeric(old)))
            }
        })
    }

    fn index_slot(&mut self, slot: u32, value: &J::Value) -> JsResult<J, Option<u32>> {
        let js = self.js;
        let map = if let Some(map) = &self.identities {
            map
        } else {
            let map = js.new_instance("Map", &[])?;
            let entries = (0..slot).zip(&self.values);
            for (index, old) in entries.filter(|(_, old)| !negative_zero(js.numeric(old))) {
                js.call_static(&map, "set", &[old.clone(), js.number(f64::from(index))])?;
            }
            self.identities.insert(map)
        };
        let previous = js.call_static(map, "get", std::slice::from_ref(value))?;
        if !js.is_undefined(&previous) {
            return super::executor_codec::effect_id(js, &previous).map(Some);
        }
        js.call_static(map, "set", &[value.clone(), js.number(f64::from(slot))])?;
        Ok(None)
    }

    pub(super) fn optional(&mut self, value: J::Value) -> JsResult<J, Value> {
        if self.js.is_undefined(&value) {
            Ok(Value::Null)
        } else {
            self.put(value)
        }
    }
}

fn negative_zero(number: Option<f64>) -> bool {
    number.is_some_and(|n| n == 0.0 && n.is_sign_negative())
}
