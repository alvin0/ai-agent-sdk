mod dependency;

use super::{Js, JsResult, overlay};
use crate::js_glue::{Type, callback::bind_callback};

pub(super) fn dispatch<J: Js>(js: J, args: J::Value, hooks: J::Value) -> JsResult<J> {
    let name = js.text(&js.get(&args, "0")?).unwrap_or_default();
    let first = js.get(&args, "1")?;
    if name == "dependency" {
        return dependency::tool(js, &hooks, first, js.get(&args, "2")?);
    }
    let tool = ResultTool { js, host: first, hooks };
    tool.build()
}

struct ResultTool<J: Js> {
    js: J,
    host: J::Value,
    hooks: J::Value,
}

impl<J: Js> ResultTool<J> {
    fn build(&self) -> JsResult<J> {
        let js = self.js;
        let template = self.template()?;
        let state = js.record(&[("host", self.host.clone()), ("hooks", self.hooks.clone())])?;
        let execute = bind_callback(js, &state, move |[state, args, _]| {
            ResultTool {
                js,
                host: js.get(&state, "host")?,
                hooks: js.get(&state, "hooks")?,
            }
            .execute(args)
        })?;
        let tool = overlay(js, template, &[("execute", execute)])?;
        js.call(&js.global_value("Object")?, "freeze", &[tool])
    }

    fn template(&self) -> JsResult<J> {
        let js = self.js;
        let template = js.get(&self.hooks, "template")?;
        if !js.is_undefined(&template) {
            return Ok(template);
        }
        let metadata = self.policy("result.metadata", js.undefined(), js.undefined())?;
        let parse = bind_callback(js, &self.hooks, move |[hooks, raw, _]| parse(js, &hooks, raw))?;
        js.set(&metadata, "parse", &parse)?;
        js.set(
            &metadata,
            "isConcurrencySafe",
            &js.function(move |_| Ok(js.boolean(true)))?,
        )?;
        js.set(&metadata, "execute", &js.function(move |_| Ok(js.undefined()))?)?;
        let template = js.call(&self.hooks, "defineTool", &[metadata])?;
        js.set(&self.hooks, "template", &template)?;
        Ok(template)
    }

    fn policy(&self, operation: &str, value: J::Value, effect: J::Value) -> JsResult<J> {
        self.js
            .call(&self.hooks, "policy", &[self.js.string(operation), value, effect])
    }

    fn execute(&self, args: J::Value) -> JsResult<J> {
        let js = self.js;
        let member = self.member(&args)?;
        let outcome = js.get(&member, "outcome")?;
        let data = js.record(&[("member", member.clone()), ("outcome", outcome)])?;
        let effect = bind_callback(js, &data, move |[data, kind, _]| read(js, &data, &kind))?;
        let page = self.policy("result.read", args, effect)?;
        let result = js.get(&page, "result")?;
        if js.truthy(&js.opt_get(&result, "retainStructured")?) {
            js.call(
                &js.global_value("Reflect")?,
                "deleteProperty",
                &[result.clone(), js.string("retainStructured")],
            )?;
            js.set(&result, "structured", &js.get(&data, "structured")?)?;
        }
        let output = js.call(&self.hooks, "statusOnly", &[member])?;
        js.spread(&output, page)?;
        Ok(output)
    }

    fn member(&self, args: &J::Value) -> JsResult<J> {
        let js = self.js;
        let found = bind_callback(js, args, move |[args, member, _]| {
            Ok(js.boolean(js.equal(&js.get(&member, "name")?, &js.get(&args, "target")?)))
        })?;
        let member = js.call(&js.call(&self.host, "members", &[])?, "find", &[found])?;
        if !js.nullish(&member) {
            return Ok(member);
        }
        let member = js.call(&self.host, "retainedResult", &[js.get(args, "target")?])?;
        if !js.is_undefined(&member) {
            return Ok(member);
        }
        let message = js.call(
            &js.string("unknown A2A member '"),
            "concat",
            &[js.get(args, "target")?, js.string("'")],
        )?;
        Err(js.throw(js.new_instance("Error", &[message])?))
    }
}

fn parse<J: Js>(js: J, hooks: &J::Value, raw: J::Value) -> JsResult<J> {
    let valid = js.type_of(&raw) == Type::Object && !js.is_array(&raw)?;
    let effect = bind_callback(js, &raw, move |[raw, key, _]| {
        if js.equal(&key, &js.string("keys")) {
            return js.call(&js.global_value("Object")?, "keys", &[raw]);
        }
        let value = js.call(&js.global_value("Reflect")?, "get", &[raw, key.clone()])?;
        if js.is_undefined(&value) || (js.equal(&key, &js.string("field")) && js.type_of(&value) == Type::Null) {
            return Ok(js.null());
        }
        if js.type_of(&value) == Type::String || js.numeric(&value).is_some_and(f64::is_finite) {
            return Ok(value);
        }
        Ok(js.boolean(false))
    })?;
    js.call(hooks, "policy", &[js.string("result.parse"), js.boolean(valid), effect])
}

fn read<J: Js>(js: J, data: &J::Value, kind: &J::Value) -> JsResult<J> {
    let outcome = js.get(data, "outcome")?;
    if js.equal(kind, &js.string("structured")) {
        let structured = js.opt_get(&outcome, "structured")?;
        js.set(data, "structured", &structured)?;
        return js.call(&js.global_value("JSON")?, "stringify", &[structured]);
    }
    if !js.truthy(&outcome) {
        return Ok(outcome);
    }
    let kind = js.get(&outcome, "kind")?;
    let status = js.get(&outcome, "status")?;
    let text = js.get(&outcome, "text")?;
    let message = if js.equal(&js.get(&outcome, "kind")?, &js.string("failed")) {
        js.get(&outcome, "message")?
    } else {
        js.undefined()
    };
    js.record(&[
        ("kind", kind),
        ("status", status),
        ("text", text),
        ("message", message),
        ("error", js.get(&js.get(data, "member")?, "error")?),
    ])
}
