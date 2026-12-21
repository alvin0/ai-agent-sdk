use super::{Js, JsResult, Type, options, policy, session_config::hook};
use crate::js_glue::{callback::callback_with, session::freeze};
use serde_json::{Value, json};

pub(super) fn capture<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let kind = js.get_static(args, "0")?;
    let input = js.get_static(args, "1")?;
    let invocation = js.text(&kind).as_deref() == Some("invocation");
    let hooks = js.get_static(args, if invocation { "3" } else { "2" })?;
    let (operation, context, callbacks) = if invocation {
        let selection = js.get_static(args, "2")?;
        let present = !js.is_undefined(&selection);
        (
            "invocationOptions",
            js.boolean(present),
            invocation_callbacks(js, &hooks, selection)?,
        )
    } else {
        ("sessionOptions", js.undefined(), session_callbacks(js, &hooks)?)
    };
    let args = js.array(&[js.string(operation), input, callbacks, context, js.undefined(), hooks])?;
    options::capture(js, &args)
}

fn invocation_callbacks<J: Js>(js: J, hooks: &J::Value, selection: J::Value) -> JsResult<J> {
    let context = js.array(&[hooks.clone(), selection])?;
    let model = callback_with(js, &context, |js, context, args| {
        hook(
            js,
            &js.get_static(&context, "0")?,
            "resolveAgentModel",
            &[js.get_static(&context, "1")?, argument(js, args)],
        )
    })?;
    let structured = callback_with(js, hooks, |js, hooks, args| {
        StructuredOutput::new(js, &hooks).capture(argument(js, args))
    })?;
    js.record_static(&[
        ("structuredOutput", structured),
        ("signal", js.get_static(hooks, "optionalAbortSignal")?),
        (
            "additionalInstructions",
            js.get_static(hooks, "captureAdditionalInstructions")?,
        ),
        ("model", model),
    ])
}

fn session_callbacks<J: Js>(js: J, hooks: &J::Value) -> JsResult<J> {
    let callbacks = js.object()?;
    for (field, helper) in [
        ("approvals", "captureApprovalBroker"),
        ("spillStore", "captureSpillStore"),
        ("userInput", "captureUserInputBroker"),
        ("interceptors", "captureInterceptors"),
        ("contextSections", "captureRuntimeContextSections"),
        ("hooks", "captureTurnHooks"),
        ("usagePolicy", "captureUsagePolicy"),
        ("imageRetention", "resolveImageRetention"),
        ("toolErrorRendering", "resolveToolErrorRendering"),
        ("memory", "captureMemoryBinding"),
        ("experimentalCodeMode", "captureSessionCodeMode"),
    ] {
        js.set_static(&callbacks, field, &js.get_static(hooks, helper)?)?;
    }
    for (field, helper) in [
        ("tools", "captureToolDefinitions"),
        ("toolSources", "captureToolSources"),
        ("experimentalPrograms", "captureGrantList"),
        ("skills", "captureRuntimeSkillSources"),
    ] {
        let callback = callback_with(js, hooks, move |js, hooks, args| {
            let value = argument(js, args);
            if js.is_undefined(&value) {
                Ok(value)
            } else {
                hook(js, &hooks, helper, &[value])
            }
        })?;
        js.set_static(&callbacks, field, &callback)?;
    }
    let lifecycle = callback_with(js, hooks, |js, hooks, args| {
        let captured = hook(js, &hooks, "captureLifecycleHookOptions", &[argument(js, args)])?;
        js.get_static(&captured, "lifecycleHooks")
    })?;
    js.set_static(&callbacks, "lifecycleHooks", &lifecycle)?;
    Ok(callbacks)
}

fn argument<J: Js>(js: J, args: &[J::Value]) -> J::Value {
    args.first().cloned().unwrap_or_else(|| js.undefined())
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
