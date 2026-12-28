use super::{Js, JsResult, Type, capture_effects_with, from_host, scalar, to_host};
use crate::js_glue::{capability_data, leaf_effect::freeze, sync_policy::slot};
use serde_json::{Map, Value, json};

pub(super) fn capture<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let operation = js.text(&js.get(args, "0")?).unwrap_or_default();
    let input = js.get(args, "1")?;
    let captures = js.get(args, "2")?;
    let context = js.get(args, "3")?;
    let rebuild = js.get(args, "4")?;
    let team = operation == "teamOptions";
    let facts = if team {
        Value::Null
    } else {
        from_host(
            js,
            js.record(&[("present", js.boolean(!js.is_undefined(&input))), ("context", context)])?,
        )?
    };
    let mut values = Options {
        js,
        api: js.get(args, "5")?,
        session: matches!(operation.as_str(), "invocationOptions" | "sessionOptions"),
        values: vec![js.undefined(), input],
        captures,
    };
    let result = capture_effects_with::<J>(
        |host| crate::composition::dispatch(&operation, &facts, host),
        |kind, payload| values.effect(kind, payload),
        |fault| rehydrate(js, fault, &rebuild, team),
    )?;
    Ok(values.get(&result))
}

fn rehydrate<J: Js>(js: J, fault: &Value, rebuild: &J::Value, team: bool) -> J::Error {
    let rebuilt = if js.is_undefined(rebuild) {
        let kind = match (team, fault.get("name").and_then(Value::as_str)) {
            (true, _) | (_, Some("TypeError")) => "TypeError",
            (_, Some("RangeError")) => "RangeError",
            _ => "Error",
        };
        to_host(js, fault.get("message").unwrap_or(&Value::Null)).and_then(|message| js.new_instance(kind, &[message]))
    } else {
        to_host(js, fault).and_then(|fault| js.invoke(rebuild, &js.undefined(), &[fault]))
    };
    match rebuilt {
        Ok(error) => js.throw(error),
        Err(error) => error,
    }
}

struct Options<J: Js> {
    js: J,
    api: J::Value,
    session: bool,
    values: Vec<J::Value>,
    captures: J::Value,
}

impl<J: Js> Options<J> {
    fn get(&self, slot: &Value) -> J::Value {
        slot.as_u64()
            .and_then(|id| usize::try_from(id).ok())
            .and_then(|id| self.values.get(id))
            .cloned()
            .unwrap_or_else(|| self.js.undefined())
    }

    fn retain(&mut self, value: J::Value) -> Value {
        if self.js.is_undefined(&value) {
            return json!(0);
        }
        let index = self.values.len();
        self.values.push(value);
        json!(index)
    }

    fn object(&self, slot: &Value) -> JsResult<J> {
        capability_data::valid_object(self.js, self.get(slot))
    }

    fn effect(&mut self, kind: &str, payload: Value) -> JsResult<J, Value> {
        let js = self.js;
        let arg = |index| slot(&payload, index);
        match kind {
            "keys" => {
                let keys = js.call_static(&js.global_value("Reflect")?, "ownKeys", &[self.object(&payload)?])?;
                js.elements(&keys)?
                    .into_iter()
                    .map(|key| scalar(js, key))
                    .collect::<JsResult<J, Vec<_>>>()
                    .map(Value::Array)
            }
            "object" => {
                self.object(&payload)?;
                Ok(Value::Null)
            }
            "value" => scalar(js, self.get(&payload)),
            "type" => Ok(json!(kind_of(js, &self.get(&payload))?)),
            "elementTypes" => js
                .elements(&self.get(&payload))?
                .iter()
                .map(|value| kind_of(js, value))
                .collect::<JsResult<J, Vec<_>>>()
                .map(|types| json!(types)),
            "length" => from_host(js, js.get_static(&self.get(&payload), "length")?),
            "readMany" => self.read_many(arg(0), arg(1)),
            "array" => {
                let values = js.call_static(&self.api, "arrayData", &[self.get(arg(0)), to_host(js, arg(1))?])?;
                Ok(Value::Array(
                    js.elements(&values)?
                        .into_iter()
                        .map(|item| self.retain(item))
                        .collect(),
                ))
            }
            _ => self.retain_effect(kind, &payload),
        }
    }

    fn retain_effect(&mut self, kind: &str, payload: &Value) -> JsResult<J, Value> {
        let js = self.js;
        let arg = |index| slot(payload, index);
        let retained = match kind {
            "read" => capability_data::own_data(js, self.object(arg(0))?, self.property_key(arg(1))?, arg(2) == true)?,
            "method" => self.callback(
                "method",
                js.record_static(&[("key", self.property_key(arg(1))?), ("required", to_host(js, arg(2))?)])?,
                self.get(arg(0)),
            )?,
            "capture" => self.callback(arg(0).as_str().unwrap_or_default(), self.get(arg(1)), self.get(arg(2)))?,
            "record" => self.record(payload)?,
            "arrayResult" => {
                let items = payload
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|id| self.get(id))
                    .collect::<Vec<_>>();
                freeze(js, js.array(&items)?)?
            }
            "literal" => to_host(js, payload)?,
            _ => return Err(js.error("Error", &format!("Unknown composition property effect: {kind}"))),
        };
        Ok(self.retain(retained))
    }

    fn property_key(&self, key: &Value) -> JsResult<J> {
        match key.as_str() {
            Some(key) => Ok(self.js.string(key)),
            None => to_host(self.js, key),
        }
    }

    fn callback(&self, key: &str, value: J::Value, receiver: J::Value) -> JsResult<J> {
        let js = self.js;
        if self.session {
            return super::agent_options::field(js, &self.api, key, (&self.captures, value));
        }
        let callback = js.get(&self.captures, key)?;
        if js.type_of(&callback) != Type::Function {
            let message = if key == "method" {
                "captures.method is not a function"
            } else {
                "captures[key] is not a function"
            };
            return Err(js.error("TypeError", message));
        }
        js.invoke(&callback, &self.captures, &[value, receiver])
    }

    fn read_many(&mut self, slot: &Value, keys: &Value) -> JsResult<J, Value> {
        let js = self.js;
        let source = self.object(slot)?;
        let mut fields = Map::new();
        let rows = js.call_static(&self.api, "readDataFields", &[source.clone(), to_host(js, keys)?])?;
        if !js.is_undefined(&rows) {
            let mut values = js.elements(&rows)?.into_iter();
            while let (Some(key), Some(value)) = (values.next(), values.next()) {
                fields.insert(js.text(&key).unwrap_or_default(), self.retain(value));
            }
            return Ok(Value::Object(fields));
        }
        for key in keys.as_array().into_iter().flatten() {
            let value = capability_data::own_data(js, source.clone(), self.property_key(key)?, false)?;
            if let Some(key) = key.as_str().filter(|_| !js.is_undefined(&value)) {
                fields.insert(key.to_owned(), self.retain(value));
            }
        }
        Ok(Value::Object(fields))
    }

    fn record(&self, payload: &Value) -> JsResult<J> {
        let entries = payload
            .as_object()
            .into_iter()
            .flatten()
            .map(|(key, slot)| (key.as_str(), self.get(slot)))
            .collect::<Vec<_>>();
        freeze(self.js, self.js.record(&entries)?)
    }
}

fn kind_of<J: Js>(js: J, value: &J::Value) -> JsResult<J, &'static str> {
    Ok(match js.type_of(value) {
        Type::Undefined => "undefined",
        Type::Null | Type::Object => "object",
        Type::Boolean => "boolean",
        Type::Number => "number",
        Type::String => "string",
        Type::Function => "function",
        Type::Other => {
            let prototype = js.get_static(&js.global_value("Object")?, "prototype")?;
            let tag = js.invoke(&js.get_static(&prototype, "toString")?, value, &[])?;
            if js.equal(&tag, &js.string("[object Symbol]")) {
                "symbol"
            } else {
                "bigint"
            }
        }
    })
}
