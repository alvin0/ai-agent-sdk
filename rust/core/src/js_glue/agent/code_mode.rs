mod resolve;

use super::{Js, JsResult, overlay};
use crate::{
    js_glue::{Type, callback::callback_with},
    tool::{definition::positive_safe_integer, grant},
};

const SCOPE: &[&str] = &["allow", "maxCalls", "exposure", "limits"];
const AGENT: &[&str] = &["allow", "maxCalls", "exposure", "limits", "toolName", "provider"];

pub(super) fn dispatch<J: Js>(js: J, args: &J::Value, hooks: &J::Value) -> JsResult<J> {
    let input = js.get(args, "1")?;
    let mode = CodeMode { js, hooks };
    match js.text(&js.get(args, "0")?).as_deref() {
        Some("provider") => mode.provider(input),
        Some("agent") => mode.agent(input),
        Some("session") => {
            if js.is_undefined(&input) || js.equal(&input, &js.boolean(false)) {
                return Ok(input);
            }
            mode.fields(&input, SCOPE)?;
            mode.scope(&input)
        }
        Some("field") => {
            if js.is_undefined(&input) {
                js.object()
            } else {
                js.record(&[("experimentalCodeMode", input)])
            }
        }
        Some("bind") => mode.bind(input, js.get(args, "2")?),
        Some("resolve") => mode.resolve(input, js.get(args, "2")?, (js.get(args, "3")?, js.get(args, "4")?)),
        _ => Err(js.error("TypeError", "Unknown code mode operation")),
    }
}

struct CodeMode<'a, J: Js> {
    js: J,
    hooks: &'a J::Value,
}

impl<J: Js> CodeMode<'_, J> {
    fn hook(&self, key: &str, args: &[J::Value]) -> JsResult<J> {
        self.js.call(self.hooks, key, args)
    }

    fn freeze(&self, value: J::Value) -> JsResult<J> {
        self.js.call(&self.js.global_value("Object")?, "freeze", &[value])
    }

    fn error(&self, message: &str) -> J::Error {
        self.js.error("TypeError", message)
    }

    fn named_error(&self, message: &str, name: J::Value) -> JsResult<J> {
        let js = self.js;
        let message = js.call(&js.string(message), "concat", &[name])?;
        Err(js.throw(js.new_instance("TypeError", &[message])?))
    }

    fn object_value(&self, input: &J::Value) -> JsResult<J, ()> {
        let js = self.js;
        if js.type_of(input) != Type::Object || js.is_array(input)? {
            return Err(self.error("Expected a composition data object"));
        }
        Ok(())
    }

    fn field(&self, input: &J::Value, key: J::Value, required: bool) -> JsResult<J> {
        let js = self.js;
        let descriptor = js.call(
            &js.global_value("Object")?,
            "getOwnPropertyDescriptor",
            &[input.clone(), key],
        )?;
        if js.is_undefined(&descriptor) {
            return if required {
                Err(self.error("Required composition data field is absent"))
            } else {
                Ok(js.undefined())
            };
        }
        if !js.has(&descriptor, "value")? {
            return Err(self.error("Composition metadata must not use accessors"));
        }
        js.get(&descriptor, "value")
    }

    fn optional(&self, input: &J::Value, key: &str) -> JsResult<J> {
        self.field(input, self.js.string(key), false)
    }

    fn fields(&self, input: &J::Value, allowed: &[&str]) -> JsResult<J, ()> {
        let js = self.js;
        self.object_value(input)?;
        let keys = js.call(&js.global_value("Reflect")?, "ownKeys", std::slice::from_ref(input))?;
        for key in js.elements(&keys)? {
            if !js.text(&key).is_some_and(|key| allowed.contains(&key.as_str())) {
                return Err(self.error("Unsupported experimentalCodeMode option"));
            }
        }
        Ok(())
    }

    fn limits(&self, input: J::Value) -> JsResult<J> {
        let js = self.js;
        self.object_value(&input)?;
        let object = js.global_value("Object")?;
        let keys = js.call(&object, "keys", std::slice::from_ref(&input))?;
        let mut entries = Vec::new();
        for key in js.elements(&keys)? {
            let value = self.field(&input, key.clone(), true)?;
            if !js.numeric(&value).is_some_and(positive_safe_integer) {
                return Err(self.error("Invalid code mode limit"));
            }
            entries.push(js.array(&[key, value])?);
        }
        self.freeze(js.call(&object, "fromEntries", &[js.array(&entries)?])?)
    }

    fn provider(&self, input: J::Value) -> JsResult<J> {
        let js = self.js;
        if js.is_undefined(&input) {
            return Ok(input);
        }
        self.object_value(&input)?;
        let id = self.field(&input, js.string("id"), true)?;
        if js.type_of(&id) != Type::String || !js.truthy(&id) {
            return Err(self.error("Invalid code mode provider id"));
        }
        let limits = self.optional(&input, "limits")?;
        let method = js.get(&input, "createTool")?;
        if js.type_of(&method) != Type::Function {
            return Err(self.error("Required capability method is absent"));
        }
        let bound = js.record(&[("method", method), ("receiver", input)])?;
        let create = callback_with(js, &bound, |js, bound, args| {
            js.invoke(&js.get(&bound, "method")?, &js.get(&bound, "receiver")?, args)
        })?;
        let captured = js.record(&[("id", id), ("createTool", create)])?;
        if !js.is_undefined(&limits) {
            js.define(&captured, "limits", &self.limits(limits)?)?;
        }
        self.freeze(captured)
    }

    fn scope(&self, input: &J::Value) -> JsResult<J> {
        let js = self.js;
        let exposure = self.optional(input, "exposure")?;
        if !js.is_undefined(&exposure) && !js.text(&exposure).is_some_and(|value| grant::valid_exposure(&value)) {
            return Err(self.error("Invalid exposure"));
        }
        let limits = self.optional(input, "limits")?;
        let allow = self.optional(input, "allow")?;
        let result = js.object()?;
        if !js.is_undefined(&allow) {
            js.set(&result, "allow", &self.hook("captureAllow", &[allow])?)?;
        }
        let max_calls = self.optional(input, "maxCalls")?;
        if !js.is_undefined(&max_calls) {
            let maximum = self.max_calls()?;
            if !js
                .numeric(&max_calls)
                .is_some_and(|value| grant::valid_call_limit(value, maximum))
            {
                return Err(self.error("Invalid code mode maxCalls"));
            }
            js.set(&result, "maxCalls", &max_calls)?;
        }
        if !js.is_undefined(&exposure) {
            js.set(&result, "exposure", &exposure)?;
        }
        if !js.is_undefined(&limits) {
            js.set(&result, "limits", &self.limits(limits)?)?;
        }
        self.freeze(result)
    }

    fn agent(&self, input: J::Value) -> JsResult<J> {
        let js = self.js;
        if js.is_undefined(&input) || js.equal(&input, &js.boolean(true)) {
            return Ok(input);
        }
        self.fields(&input, AGENT)?;
        let provider = self.provider(self.optional(&input, "provider")?)?;
        let name = self.optional(&input, "toolName")?;
        if !js.is_undefined(&name) {
            if js.type_of(&name) != Type::String || !js.truthy(&name) {
                return Err(self.error("Invalid toolName"));
            }
            if js.truthy(&self.hook("isModeControl", std::slice::from_ref(&name))?) {
                return self.named_error("Reserved SDK control tool: ", name);
            }
        }
        let captured = overlay(js, self.scope(&input)?, &[])?;
        if !js.is_undefined(&provider) {
            js.set(&captured, "provider", &provider)?;
        }
        if !js.is_undefined(&name) {
            js.set(&captured, "toolName", &name)?;
        }
        self.freeze(captured)
    }

    fn max_calls(&self) -> JsResult<J, f64> {
        Ok(f64::from(crate::agent_loop::program_constants::MAX_PROGRAM_CALLS))
    }
}
