mod facts;
mod manifest;

use super::{Js, JsResult, Type};
use crate::{js_json_utf16, skill};
use serde_json::{Value, json};

pub(super) fn dispatch<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let method = js.get_static(args, "0")?;
    let value = js.get_static(args, "1")?;
    let option = js.get_static(args, "2")?;
    let glue = Definition {
        js,
        candidate_error: js.get_static(args, "3")?,
    };
    match js.text(&method).as_deref() {
        Some("define") => glue.define(&value, &option),
        Some("summary") => glue.summary(&value),
        Some("source") => glue.source(&value),
        Some("provider") => {
            glue.check("providerDefinition", &value, &Value::Null)?;
            Ok(value)
        }
        Some("candidate") => {
            glue.check("candidateDefinition", &value, &glue.encode(option)?)?;
            Ok(js.undefined())
        }
        Some("identity") => {
            let option = if js.is_undefined(&option) {
                js.string("skill")
            } else {
                option
            };
            let id = glue.identity(value);
            glue.policy(
                "identity",
                &glue.encode(js.record(&[("id", id), ("label", option)])?)?,
                |_, _| Ok(Value::Null),
            )?;
            Ok(js.undefined())
        }
        Some("path") => {
            let length = js.get_static(&value, "length")?;
            let label = js.call_static(&js.string("skill '"), "concat", &[option, js.string("'")])?;
            let context = js.record(&[("path", value), ("length", length), ("label", label)])?;
            glue.policy("path", &glue.encode(context)?, |_, _| Ok(Value::Null))?;
            Ok(js.undefined())
        }
        _ => Err(js.error("TypeError", "Unknown skill definition operation")),
    }
}

struct Definition<J: Js> {
    js: J,
    candidate_error: J::Value,
}

impl<J: Js> Definition<J> {
    fn define(&self, input: &J::Value, freeze: &J::Value) -> JsResult<J> {
        let js = self.js;
        self.check("definition", input, &Value::Null)?;
        let raw = js.get_static(input, "resources")?;
        let raw = if js.nullish(&raw) { js.object()? } else { raw };
        let resources = self.entries(raw)?;
        for entry in &resources {
            self.check_resource(entry, js.get_static(input, "id")?)?;
        }
        let resources = js.call_static(&js.global_value("Object")?, "fromEntries", &[js.array(&resources)?])?;
        let manifest = self.manifest(input, &resources)?;
        let record = js.record(&[
            ("kind", js.string(skill::INLINE_KIND)),
            ("id", js.get_static(input, "id")?),
            (
                "name",
                self.default(js.get_static(input, "name")?, || js.get_static(input, "id"))?,
            ),
            ("description", js.get_static(input, "description")?),
        ])?;
        self.copy_optional(&record, input, "whenToUse")?;
        js.define(&record, "instructions", &js.get_static(input, "instructions")?)?;
        js.define(&record, "resources", &resources)?;
        js.define(&record, "resourceManifest", &manifest)?;
        let mut invocation = Vec::new();
        for (name, default) in skill::DEFAULT_INVOCATION {
            let policy = js.get_static(input, "invocation")?;
            let flag = self.default(js.opt_get_static(&policy, name)?, || Ok(js.boolean(default)))?;
            invocation.push((name, flag));
        }
        js.define(&record, "invocation", &js.record(&invocation)?)?;
        for (key, default) in skill::DEFAULT_ORIGINS {
            let value = self.default(js.get_static(input, key)?, || Ok(js.string(default)))?;
            js.define(&record, key, &value)?;
        }
        self.copy_optional(&record, input, "resourceBase")?;
        self.copy_optional(&record, input, "path")?;
        self.copy_optional(&record, input, "metadata")?;
        js.invoke(freeze, &js.undefined(), &[record])
    }

    fn source(&self, source: &J::Value) -> JsResult<J> {
        let js = self.js;
        if js.equal(&js.get_static(source, "kind")?, &js.string(skill::INLINE_KIND)) {
            self.check("definition", source, &Value::Null)?;
            for entry in self.entries(js.get_static(source, "resources")?)? {
                self.check_resource(&entry, js.get_static(source, "id")?)?;
            }
            self.validate_declared(source)?;
        } else {
            self.check("providerDefinition", source, &Value::Null)?;
        }
        Ok(js.undefined())
    }

    fn summary(&self, skill: &J::Value) -> JsResult<J> {
        let js = self.js;
        let record = js.record(&[
            ("id", js.get_static(skill, "id")?),
            ("name", js.get_static(skill, "name")?),
            ("description", js.get_static(skill, "description")?),
        ])?;
        self.copy_optional(&record, skill, "whenToUse")?;
        js.define(&record, "invocation", &js.get_static(skill, "invocation")?)?;
        for (key, _) in skill::DEFAULT_ORIGINS {
            js.define(&record, key, &js.get_static(skill, key)?)?;
        }
        self.copy_optional(&record, skill, "resourceBase")?;
        self.freeze(record)
    }

    fn copy_optional(&self, record: &J::Value, input: &J::Value, key: &'static str) -> JsResult<J, ()> {
        let js = self.js;
        if !js.is_undefined(&js.get_static(input, key)?) {
            let mut value = js.get_static(input, key)?;
            if key == "metadata" {
                value = js.global_call("structuredClone", &[value])?;
            }
            js.set(record, key, &value)?;
        }
        Ok(())
    }

    fn default(&self, value: J::Value, fallback: impl FnOnce() -> JsResult<J>) -> JsResult<J> {
        if self.js.nullish(&value) { fallback() } else { Ok(value) }
    }

    fn freeze(&self, value: J::Value) -> JsResult<J> {
        let js = self.js;
        js.call_static(&js.global_value("Object")?, "freeze", &[value])
    }

    fn entries(&self, value: J::Value) -> JsResult<J, Vec<J::Value>> {
        let js = self.js;
        js.elements(&js.call_static(&js.global_value("Object")?, "entries", &[value])?)
    }

    fn identity(&self, value: J::Value) -> J::Value {
        if self.js.type_of(&value) == Type::String {
            value
        } else {
            self.js.string("")
        }
    }

    fn encode(&self, value: J::Value) -> JsResult<J, Value> {
        let json = self.js.stringify(value)?;
        let json = self.js.text(&json).unwrap_or_default();
        serde_json::from_str(&js_json_utf16::encode(&json))
            .map_err(|error| self.js.error("SyntaxError", &error.to_string()))
    }

    fn decode(&self, value: Value) -> JsResult<J> {
        self.js
            .parse(self.js.string(&js_json_utf16::decode_with(value.to_string(), true)))
    }

    fn policy(
        &self,
        operation: &str,
        input: &Value,
        mut dispatch: impl FnMut(&str, Value) -> JsResult<J, Value>,
    ) -> JsResult<J, Value> {
        let mut errors = Vec::new();
        let result = skill::dispatch(operation, input, &mut |kind, payload| {
            dispatch(kind, payload).map_err(|error| {
                let handle = errors.len();
                errors.push(Some(error));
                json!({"handle": handle})
            })
        });
        result.map_err(|fault| {
            let handle = fault
                .get("handle")
                .and_then(Value::as_u64)
                .and_then(|value| usize::try_from(value).ok());
            if let Some(error) = handle.and_then(|index| errors.get_mut(index)).and_then(Option::take) {
                return error;
            }
            self.fault(fault)
        })
    }

    fn fault(&self, fault: Value) -> J::Error {
        let js = self.js;
        let class = match fault.get("name").and_then(Value::as_str) {
            Some("TypeError") => "TypeError",
            Some("RangeError") => "RangeError",
            _ => "Error",
        };
        let error = self
            .decode(fault)
            .and_then(|fault| js.new_instance(class, &[js.get_static(&fault, "message")?]));
        match error {
            Ok(error) => js.throw(error),
            Err(error) => error,
        }
    }
}

fn unexpected<J: Js>(js: J, effect: &str) -> J::Error {
    js.error("Error", &format!("Unexpected skill definition effect '{effect}'"))
}
