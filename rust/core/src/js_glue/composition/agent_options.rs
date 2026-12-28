use super::{Js, JsResult, Type, options, policy, session_config::hook};
use crate::js_glue::session::freeze;
use serde_json::{Value, json};

pub(super) fn capture<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let kind = js.get_static(args, "0")?;
    let input = js.get_static(args, "1")?;
    let invocation = js.text(&kind).as_deref() == Some("invocation");
    let hooks = js.get_static(args, if invocation { "3" } else { "2" })?;
    if js.is_undefined(&input)
        || (js.type_of(&input) == Type::Object
            && js.truthy(&js.call_static(&hooks, "readDataFields", std::slice::from_ref(&input))?))
    {
        return freeze(js, js.object()?);
    }
    let (operation, selection, context) = if invocation {
        let selection = js.get_static(args, "2")?;
        let present = !js.is_undefined(&selection);
        ("invocationOptions", selection, js.boolean(present))
    } else {
        ("sessionOptions", js.undefined(), js.undefined())
    };
    let args = js.array(&[js.string(operation), input, selection, context, js.undefined(), hooks])?;
    options::capture(js, &args)
}

pub(super) fn field<J: Js>(
    js: J,
    hooks: &J::Value,
    key: &str,
    (selection, input): (&J::Value, J::Value),
) -> JsResult<J> {
    if js.is_undefined(&input) {
        return Ok(input);
    }
    let helper = match key {
        "structuredOutput" => return StructuredOutput::new(js, hooks).capture(input),
        "model" => return hook(js, hooks, "resolveAgentModel", &[selection.clone(), input]),
        "lifecycleHooks" => {
            let captured = hook(js, hooks, "captureLifecycleHookOptions", &[input])?;
            return js.get_static(&captured, "lifecycleHooks");
        }
        "signal" => "optionalAbortSignal",
        "additionalInstructions" => "captureAdditionalInstructions",
        "approvals" => "captureApprovalBroker",
        "spillStore" => "captureSpillStore",
        "userInput" => "captureUserInputBroker",
        "interceptors" => "captureInterceptors",
        "contextSections" => "captureRuntimeContextSections",
        "hooks" => "captureTurnHooks",
        "usagePolicy" => "captureUsagePolicy",
        "imageRetention" => "resolveImageRetention",
        "toolErrorRendering" => "resolveToolErrorRendering",
        "memory" => "captureMemoryBinding",
        "experimentalCodeMode" => "captureSessionCodeMode",
        "tools" => "captureToolDefinitions",
        "toolSources" => "captureToolSources",
        "experimentalPrograms" => "captureGrantList",
        "skills" => "captureRuntimeSkillSources",
        _ => return Err(js.error("TypeError", "Unknown runtime option")),
    };
    hook(js, hooks, helper, &[input])
}

struct StructuredOutput<'a, J: Js> {
    js: J,
    hooks: &'a J::Value,
    output: J::Value,
    schema: J::Value,
    parser: J::Value,
    format: J::Value,
    result: J::Value,
}

impl<'a, J: Js> StructuredOutput<'a, J> {
    fn new(js: J, hooks: &'a J::Value) -> Self {
        Self {
            js,
            hooks,
            output: js.undefined(),
            schema: js.undefined(),
            parser: js.undefined(),
            format: js.undefined(),
            result: js.undefined(),
        }
    }

    fn capture(mut self, input: J::Value) -> JsResult<J> {
        let js = self.js;
        policy(js, "agentStructuredOutput", &Value::Null, |kind, _| match kind {
            "object" => {
                self.output = hook(js, self.hooks, "objectValue", std::slice::from_ref(&input))?;
                Ok(Value::Null)
            }
            "schema" => {
                self.schema = hook(js, self.hooks, "objectValue", &[self.field(&self.output, "schema")?])?;
                Ok(Value::Null)
            }
            "parser" => {
                self.parser = self.field(&self.schema, "parse")?;
                Ok(json!(js.type_of(&self.parser) == Type::Function))
            }
            "format" => self.format(),
            "result" => {
                self.result = self.finish()?;
                Ok(Value::Null)
            }
            _ => Err(js.error("Error", "Unknown structured output effect")),
        })?;
        Ok(self.result)
    }

    fn field(&self, target: &J::Value, name: &'static str) -> JsResult<J> {
        hook(self.js, self.hooks, "ownData", &[target.clone(), self.js.string(name)])
    }

    fn format(&mut self) -> JsResult<J, Value> {
        let js = self.js;
        let format = js.record_static(&[
            ("type", js.string("json_schema")),
            ("name", self.field(&self.output, "name")?),
            ("schema", self.field(&self.schema, "jsonSchema")?),
        ])?;
        self.format = hook(js, self.hooks, "captureOutputFormat", &[format])?;
        let kind = js.get_static(&self.format, "type")?;
        Ok(json!(js.text(&kind).as_deref() == Some("json_schema")))
    }

    fn finish(&self) -> JsResult<J> {
        let js = self.js;
        let name = js.get_static(&self.format, "name")?;
        let schema = js.get_static(&self.format, "schema")?;
        let parser = js.call_static(&self.parser, "bind", std::slice::from_ref(&self.schema))?;
        let schema = freeze(js, js.record_static(&[("jsonSchema", schema), ("parse", parser)])?)?;
        freeze(js, js.record_static(&[("name", name), ("schema", schema)])?)
    }
}
