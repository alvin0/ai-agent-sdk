use super::{Definition, Js, JsResult, Type, Value, sync_policy};

impl<J: Js> Definition<J> {
    pub(super) fn capture_value(&self, input: &J::Value, argument: &Value) -> JsResult<J, Value> {
        let js = self.js;
        let key = self.host_value(sync_policy::slot(argument, 0))?;
        let operation = sync_policy::slot(argument, 1).as_str().unwrap_or_default();
        let value = match operation {
            "code" => return self.code(js.get(input, "experimentalCodeMode")?),
            "effort" => self.defined(input, "effort")?,
            "list" => self.freeze_list(self.at(input, &key)?)?,
            "optionalList" => {
                if js.is_undefined(&self.at(input, &key)?) {
                    js.undefined()
                } else {
                    self.freeze_list(self.at(input, &key)?)?
                }
            }
            "native" => self.native(input)?,
            "skillOptions" => self.api("resolveSkillOptions", &[js.get(input, "skillOptions")?])?,
            "context" => {
                let value = self.api("captureContextSections", &[js.get(input, "contextSections")?])?;
                if js.nullish(&value) {
                    self.freeze(js.array(&[])?)?
                } else {
                    value
                }
            }
            "output" => self.output(js.get(input, "outputFormat")?)?,
            "memory" => self.api("resolveMemoryConfig", &[js.get(input, "memory")?])?,
            "compaction" => {
                if js.equal(&js.get(input, "compaction")?, &js.boolean(false)) {
                    js.boolean(false)
                } else {
                    self.api("resolveCompactionConfig", &[js.get(input, "compaction")?])?
                }
            }
            "provider" => self.provider(input)?,
            _ => return Err(js.error("Error", "Unknown agent definition capture")),
        };
        Ok(self.reference(value))
    }

    fn defined(&self, input: &J::Value, key: &str) -> JsResult<J> {
        let js = self.js;
        let value = js.get(input, key)?;
        if js.is_undefined(&value) {
            Ok(value)
        } else {
            js.get(input, key)
        }
    }

    fn code(&self, input: J::Value) -> JsResult<J, Value> {
        let js = self.js;
        let captured = self.api("captureAgentCodeMode", &[input])?;
        let bound = self.api("bindCodeMode", &[js.undefined(), captured])?;
        let value = js.get(&self.api("codeModeField", &[bound])?, "experimentalCodeMode")?;
        if js.is_undefined(&value) {
            Ok(Value::Null)
        } else {
            Ok(self.hold(value))
        }
    }

    fn freeze(&self, value: J::Value) -> JsResult<J> {
        self.js.call(&self.js.global_value("Object")?, "freeze", &[value])
    }

    fn freeze_list(&self, value: J::Value) -> JsResult<J> {
        let js = self.js;
        if js.nullish(&value) {
            return self.freeze(js.array(&[])?);
        }
        let iterator = super::super::agent::sync_iterator(js, &value)?;
        let mut items = Vec::new();
        loop {
            let next = js.call(&iterator, "next", &[])?;
            if js.truthy(&js.get(&next, "done")?) {
                break;
            }
            items.push(js.get(&next, "value")?);
        }
        self.freeze(js.array(&items)?)
    }

    fn native(&self, input: &J::Value) -> JsResult<J> {
        let js = self.js;
        let tools = js.get(input, "nativeTools")?;
        if js.nullish(&tools) {
            return self.freeze(js.array(&[])?);
        }
        let freeze = js.function(move |[tool, _, _]| {
            let copy = super::super::agent::overlay(js, tool, &[])?;
            js.call(&js.global_value("Object")?, "freeze", &[copy])
        })?;
        self.freeze(js.call(&tools, "map", &[freeze])?)
    }

    fn provider(&self, input: &J::Value) -> JsResult<J> {
        let js = self.js;
        let output = js.get(input, "providerOptions")?;
        if js.is_undefined(&output) {
            return Ok(output);
        }
        let result = js.object()?;
        for key in ["headers", "body"] {
            if !js.is_undefined(&js.get(&js.get(input, "providerOptions")?, key)?) {
                let copied = super::super::agent::overlay(js, js.get(&js.get(input, "providerOptions")?, key)?, &[])?;
                js.set(&result, key, &self.freeze(copied)?)?;
            }
        }
        self.freeze(result)
    }

    pub(super) fn output(&self, value: J::Value) -> JsResult<J> {
        let js = self.js;
        let host = Self::new(js, self.api.clone(), value, js.undefined());
        let result = host.policy("outputFormat", Self::output_effect)?;
        Ok(host.value(&result))
    }

    fn output_effect(&self, name: &str, argument: Value) -> JsResult<J, Value> {
        let js = self.js;
        let value = &self.input;
        match name {
            "kind" => Ok(Value::from(match js.type_of(value) {
                Type::Undefined => "missing",
                Type::Object if !js.is_array(value)? => "object",
                _ => "invalid",
            })),
            "descriptor" => self.descriptor(value, &argument),
            "keys" => self.keys(value.clone()),
            "schema" => self.schema(&argument),
            _ => Ok(self.hold(self.object(&argument, true)?)),
        }
    }

    fn keys(&self, value: J::Value) -> JsResult<J, Value> {
        let js = self.js;
        let keys = js.call(&js.global_value("Reflect")?, "ownKeys", &[value])?;
        let keys = js
            .elements(&keys)?
            .into_iter()
            .map(|key| {
                if js.type_of(&key) == Type::String {
                    self.portable(key)
                } else {
                    Ok(Value::Null)
                }
            })
            .collect::<JsResult<J, Vec<_>>>()?;
        Ok(Value::Array(keys))
    }

    fn descriptor(&self, owner: &J::Value, key: &Value) -> JsResult<J, Value> {
        let js = self.js;
        let descriptor = js.call(
            &js.global_value("Object")?,
            "getOwnPropertyDescriptor",
            &[owner.clone(), self.host_value(key)?],
        )?;
        if js.is_undefined(&descriptor) || !js.has(&descriptor, "value")? {
            return Ok(Value::Null);
        }
        let value = js.get(&descriptor, "value")?;
        let text = if js.type_of(&value) == Type::String {
            self.portable(value.clone())?
        } else {
            Value::Null
        };
        Ok(serde_json::json!({"id": self.hold(value), "text": text}))
    }

    fn schema(&self, index: &Value) -> JsResult<J, Value> {
        let js = self.js;
        let limits = js.get(&self.api, "toolLimits")?;
        let options = js.object()?;
        for (name, key) in [
            ("maxObjectFields", "schemaFields"),
            ("maxArrayItems", "schemaArrayItems"),
            ("maxDepth", "schemaDepth"),
            ("maxNodes", "schemaNodes"),
            ("maxKeyBytes", "schemaKeyBytes"),
            ("maxBytes", "schemaBytes"),
        ] {
            js.set(&options, name, &js.get(&limits, key)?)?;
        }
        Ok(self.hold(self.api("snapshotJsonObject", &[self.value(index), options])?))
    }
}
