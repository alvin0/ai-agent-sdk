use super::{Js, JsResult};
use crate::{
    js_glue::Type,
    tool::{
        definition::{positive_safe_integer, schema_bound, timeout},
        limits::{self, INVALID_TOOL as INVALID},
    },
};

pub(super) fn dispatch<J: Js>(js: J, method: &str, args: &J::Value, hooks: J::Value) -> JsResult<J> {
    let input = js.get(args, "0")?;
    match method {
        "toolRender" => render(js, input),
        "toolExecutionMode" => execution_mode(js, &input, js.get(args, "1")?),
        "toolCapture" | "toolCaptureList" => {
            let capture = Capture { js, hooks };
            if method == "toolCapture" {
                capture.checked(capture.one(input), "tool definition is invalid")
            } else {
                capture.checked(capture.list(&input), "tool definition list is invalid")
            }
        }
        _ => Err(js.error("TypeError", "Unknown tool definition operation")),
    }
}

fn render<J: Js>(js: J, value: J::Value) -> JsResult<J> {
    let text = if js.is_undefined(&value) {
        js.string("(no output)")
    } else if js.type_of(&value) == Type::String {
        if js.truthy(&value) { value } else { js.string("(empty)") }
    } else {
        js.call(
            &js.global_value("JSON")?,
            "stringify",
            &[value, js.null(), js.number(2.0)],
        )?
    };
    js.array(&[js.record(&[("type", js.string("text")), ("text", text)])?])
}

pub(super) fn execution_mode<J: Js>(js: J, tool: &J::Value, args: J::Value) -> JsResult<J> {
    // The initial property probe is observable. The invocation and its second
    // property read are fail-closed, even when a classifier is a getter.
    let safe = if js.is_undefined(&js.opt_get(tool, "isConcurrencySafe")?) {
        None
    } else {
        match js.call(tool, "isConcurrencySafe", &[args]) {
            Ok(value) => Some(js.equal(&value, &js.boolean(true))),
            Err(error) => {
                js.caught(error)?;
                None
            }
        }
    };
    Ok(js.string(match crate::run_engine::execution::execution_mode_of(safe) {
        crate::run_engine::ToolMode::Parallel => "parallel",
        crate::run_engine::ToolMode::Exclusive => "exclusive",
    }))
}

struct Capture<J: Js> {
    js: J,
    hooks: J::Value,
}

impl<J: Js> Capture<J> {
    fn checked(&self, result: JsResult<J>, message: &str) -> JsResult<J> {
        let js = self.js;
        match result {
            Ok(value) => Ok(value),
            Err(error) => {
                let value = js.caught(error)?;
                let class = js.get(&self.hooks, "AgentSdkError")?;
                if js.is_instance(&value, &class)? && js.equal(&js.get(&value, "code")?, &js.string(INVALID)) {
                    return Err(js.throw(value));
                }
                let options = js.record(&[("cause", value)])?;
                Err(js.throw(js.construct(&class, &[js.string(message), js.string(INVALID), options])?))
            }
        }
    }

    fn invalid(&self) -> J::Error {
        let js = self.js;
        let error = js
            .get(&self.hooks, "AgentSdkError")
            .and_then(|class| js.construct(&class, &[js.string("tool definition is invalid"), js.string(INVALID)]));
        match error {
            Ok(value) => js.throw(value),
            Err(error) => error,
        }
    }

    fn captured(&self) -> JsResult<J> {
        let js = self.js;
        let value = js.get(&self.hooks, "captured")?;
        if !js.is_undefined(&value) {
            return Ok(value);
        }
        let captured = js.new_instance("WeakSet", &[])?;
        js.set(&self.hooks, "captured", &captured)?;
        Ok(captured)
    }

    fn one(&self, input: J::Value) -> JsResult<J> {
        let js = self.js;
        if !matches!(js.type_of(&input), Type::Object | Type::Function) {
            return Err(self.invalid());
        }
        let captured = self.captured()?;
        let control = |value: &J::Value| {
            js.call(&self.hooks, "isGeneratedControl", std::slice::from_ref(value))
                .map(|value| js.truthy(&value))
        };
        if js.truthy(&js.call(&captured, "has", std::slice::from_ref(&input))?) && control(&input)? {
            return Ok(input);
        }
        let name = self.text(&input, "name", limits::NAME_BYTES)?;
        let description = self.text(&input, "description", limits::DESCRIPTION_BYTES)?;
        let parameters = self.snapshot(self.own(&input, "parameters", true)?)?;
        let schema = self.own(&input, "experimentalOutputSchema", false)?;
        let output_schema = if js.is_undefined(&schema) {
            js.undefined()
        } else {
            let schema = self.snapshot(schema)?;
            js.call(&self.hooks, "markCapturedOutputSchema", std::slice::from_ref(&schema))?;
            schema
        };
        let fields = self.behavior(&input)?;
        let tool = js.record(&[("name", name), ("description", description), ("parameters", parameters)])?;
        for (key, value) in fields.into_iter().chain([("experimentalOutputSchema", output_schema)]) {
            if !js.is_undefined(&value) {
                js.define(&tool, key, &value)?;
            }
        }
        let tool = js.call(&js.global_value("Object")?, "freeze", &[tool])?;
        js.call(&captured, "add", std::slice::from_ref(&tool))?;
        if control(&input)? {
            return js.call(&self.hooks, "markControl", &[tool]);
        }
        Ok(tool)
    }

    fn list(&self, input: &J::Value) -> JsResult<J> {
        let js = self.js;
        if !js.is_array(input)? {
            return Err(self.invalid());
        }
        let length = js.numeric(&self.own(input, "length", true)?);
        let Some(length) = length.filter(|length| schema_bound(1, *length, f64::from(limits::TOOLS))) else {
            return Err(self.invalid());
        };
        let mut tools = Vec::new();
        let mut index = 0_u32;
        while f64::from(index) < length {
            let result = self.one(self.own(input, &index.to_string(), true)?);
            tools.push(self.checked(result, "tool definition is invalid")?);
            index += 1;
        }
        js.call(&js.global_value("Object")?, "freeze", &[js.array(&tools)?])
    }

    fn behavior(&self, input: &J::Value) -> JsResult<J, [(&'static str, J::Value); 12]> {
        let js = self.js;
        let execute = self.method(input, "execute", true)?;
        let parse = self.method(input, "parse", false)?;
        let render = self.method(input, "render", false)?;
        let meta = self.method(input, "meta", false)?;
        let concurrency = self.method(input, "isConcurrencySafe", false)?;
        let mut duration = self.own(input, "timeoutMs", false)?;
        if !js.is_undefined(&duration) {
            let normalized = js.numeric(&duration).and_then(timeout).ok_or_else(|| self.invalid())?;
            duration = js.number(normalized);
        }
        let budget = self.flag(input, "budgetExempt")?;
        let person = self.flag(input, "awaitsPerson")?;
        let completion = self.flag(input, "completionExempt")?;
        let tokens = self.own(input, "maxOutputTokens", false)?;
        if !js.is_undefined(&tokens) && !js.numeric(&tokens).is_some_and(positive_safe_integer) {
            return Err(self.invalid());
        }
        let context = self.method(input, "experimentalProgramContext", false)?;
        let omit = self.flag(input, "omitResultValue")?;
        Ok([
            ("parse", parse),
            ("execute", execute),
            ("render", render),
            ("meta", meta),
            ("timeoutMs", duration),
            ("isConcurrencySafe", concurrency),
            ("experimentalProgramContext", context),
            ("omitResultValue", omit),
            ("budgetExempt", budget),
            ("awaitsPerson", person),
            ("completionExempt", completion),
            ("maxOutputTokens", tokens),
        ])
    }

    fn own(&self, input: &J::Value, key: &str, required: bool) -> JsResult<J> {
        let js = self.js;
        let desc = js.call(
            &js.global_value("Object")?,
            "getOwnPropertyDescriptor",
            &[input.clone(), js.string(key)],
        )?;
        if js.is_undefined(&desc) && !required {
            return Ok(desc);
        }
        if js.is_undefined(&desc) || !js.has(&desc, "value")? {
            return Err(self.invalid());
        }
        js.get(&desc, "value")
    }

    fn text(&self, input: &J::Value, key: &str, max: u32) -> JsResult<J> {
        let js = self.js;
        let value = self.own(input, key, true)?;
        if js.type_of(&value) != Type::String || !js.truthy(&value) {
            return Err(self.invalid());
        }
        // Read the string once. Unpaired surrogates have the same UTF-8
        // replacement width as TextEncoder and cannot be whitespace.
        let text = js.text(&value).ok_or_else(|| self.invalid())?;
        let whitespace = |ch: char| u16::try_from(u32::from(ch)).is_ok_and(crate::js_text::is_js_whitespace);
        if u32::try_from(text.len()).map_or(true, |length| length > max)
            || text.starts_with(whitespace)
            || text.ends_with(whitespace)
        {
            return Err(self.invalid());
        }
        Ok(value)
    }

    fn snapshot(&self, value: J::Value) -> JsResult<J> {
        let js = self.js;
        let limits = js.record(&[
            ("maxObjectFields", js.number(f64::from(limits::SCHEMA_FIELDS))),
            ("maxArrayItems", js.number(f64::from(limits::SCHEMA_ARRAY_ITEMS))),
            ("maxDepth", js.number(f64::from(limits::SCHEMA_DEPTH))),
            ("maxNodes", js.number(f64::from(limits::SCHEMA_NODES))),
            ("maxKeyBytes", js.number(f64::from(limits::SCHEMA_KEY_BYTES))),
            ("maxBytes", js.number(f64::from(limits::SCHEMA_BYTES))),
        ])?;
        js.call(&self.hooks, "snapshotToolSchema", &[value, limits])
    }

    fn method(&self, input: &J::Value, key: &str, required: bool) -> JsResult<J> {
        let js = self.js;
        let function = js.get(input, key)?;
        if !required && js.is_undefined(&function) {
            return Ok(function);
        }
        if js.type_of(&function) != Type::Function {
            return Err(self.invalid());
        }
        js.call(&self.hooks, "bindToolMethod", &[function, input.clone()])
    }

    fn flag(&self, input: &J::Value, key: &str) -> JsResult<J> {
        let js = self.js;
        let value = self.own(input, key, false)?;
        if !js.is_undefined(&value) && !js.equal(&value, &js.boolean(true)) {
            return Err(self.invalid());
        }
        Ok(value)
    }
}
