mod call;
mod catalog;
mod facts;
mod resolved;
mod values;

use super::{Js, JsResult};
use crate::composition::{
    failover::member::{Projection, has_replay, projection},
    registry::normalize::{self, INVALID_INFO},
};

pub(super) use values::{array_copy, compare, number};

const INVALID_CATALOG: &str = "INVALID_CATALOG";

pub(super) fn dispatch<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let operation = js.text(&js.get_static(args, "0")?).unwrap_or_default();
    let list = js.get_static(args, "1")?;
    let arg = |key| js.get(&list, key);
    if operation == "resolved" {
        return resolved::resolve(js, &list);
    }
    if operation == "issue" {
        let issue = facts::issue(js, [arg("0")?, arg("1")?, arg("2")?])?;
        return Ok(issue.map_or_else(|| js.null(), |issue| js.string(issue)));
    }
    let metadata = Metadata {
        js,
        hooks: js.get_static(args, "2")?,
    };
    match operation.as_str() {
        "catalog" => metadata.catalog(arg("0")?, arg("1")?, (arg("2")?, arg("3")?)),
        "snapshot" => metadata.snapshot(arg("0")?, arg("1")?, (arg("2")?, arg("3")?)),
        "normalize" => metadata.normalize([arg("0")?, arg("1")?, arg("2")?], &arg("3")?),
        "defaultOutput" => metadata.default_output(&arg("0")?, &arg("1")?, arg("2")?),
        "override" => metadata.resolve_context([&arg("0")?, &arg("1")?, &arg("2")?], arg("3")?, true),
        "explicit" => metadata.explicit_output(&arg("0")?, &arg("1")?),
        "call" => metadata.resolve_call(&arg("0")?, &arg("1")?, &arg("2")?),
        "replay" => metadata.project(arg("0")?, arg("1")?, arg("2")?),
        _ => Err(js.error("TypeError", "Unknown model metadata operation")),
    }
}

struct Metadata<J: Js> {
    js: J,
    hooks: J::Value,
}

impl<J: Js> Metadata<J> {
    fn hook(&self, key: &'static str, value: J::Value) -> JsResult<J> {
        let js = self.js;
        js.invoke(&js.get(&self.hooks, key)?, &js.undefined(), &[value])
    }

    fn message(&self, prefix: &str, parts: &[J::Value]) -> JsResult<J> {
        self.js.call(&self.js.string(prefix), "concat", parts)
    }

    fn error(&self, message: J::Value, code: &str, cause: Option<J::Value>) -> JsResult<J, J::Error> {
        let js = self.js;
        let mut args = vec![message, js.string(code)];
        if let Some(cause) = cause {
            args.push(js.record_static(&[("cause", cause)])?);
        }
        let constructor = js.get_static(&self.hooks, "ModelError")?;
        Ok(js.throw(js.construct(&constructor, &args)?))
    }

    fn bytes(&self, value: &J::Value, code: &str) -> JsResult<J, J::Value> {
        let js = self.js;
        let encoding = js.call(&js.global_value("JSON")?, "stringify", std::slice::from_ref(value));
        let message = || js.string(normalize::UNSERIALIZABLE);
        let encoded = match encoding {
            Ok(encoded) if !js.is_undefined(&encoded) => encoded,
            Ok(_) => return Err(self.error(message(), code, None)?),
            Err(error) => return Err(self.error(message(), code, Some(js.caught(error)?))?),
        };
        if let Some(bytes) = js.utf8_bytes(&encoded) {
            return Ok(js.number(bytes));
        }
        let bytes = js.call(&js.new_instance("TextEncoder", &[])?, "encode", &[encoded])?;
        js.get_static(&bytes, "byteLength")
    }

    fn normalize(&self, [provider, model, info]: [J::Value; 3], options: &J::Value) -> JsResult<J> {
        let js = self.js;
        let limit = js.get_static(options, "maxBytes")?;
        let defaults = js.get_static(options, "defaults")?;
        let defaults = if js.is_undefined(&defaults) {
            js.object()?
        } else {
            defaults
        };
        if let Some(issue) = facts::issue(js, [provider.clone(), model.clone(), info.clone()])? {
            let parts = normalize::issue_message(provider, model, js.string(issue), |part| js.string(part));
            let message = self.message(normalize::PREFIX, &parts)?;
            return Err(self.error(message, INVALID_INFO, None)?);
        }
        let normalized = self.defaults(info, &defaults)?;
        let bytes = self.bytes(&normalized, INVALID_INFO)?;
        if normalize::over_budget(compare(js, bytes, limit)?) {
            let message = self.message(normalize::PREFIX, &[provider, js.string(normalize::TOO_LARGE)])?;
            return Err(self.error(message, INVALID_INFO, None)?);
        }
        Ok(normalized)
    }

    fn defaults(&self, info: J::Value, defaults: &J::Value) -> JsResult<J> {
        let js = self.js;
        let existing = js.opt_get_static(&js.get_static(&info, "context")?, "contextWindow")?;
        let inherit = |value: J::Value, key, default| {
            let present = |v| (!js.nullish(&v)).then_some(v);
            normalize::inherited(
                present(value),
                || js.get_static(defaults, key).map(present),
                || js.get(&self.hooks, default),
            )
        };
        let window = inherit(existing, "contextWindow", "DEFAULT_CONTEXT_WINDOW")?;
        let modalities = inherit(
            js.get_static(&info, "inputModalities")?,
            "inputModalities",
            "DEFAULT_INPUT_MODALITIES",
        )?;
        let object = js.global_value("Object")?;
        let record = copy_properties(js, &object, &info)?;
        let context = copy_properties(js, &object, &js.get_static(&info, "context")?)?;
        js.set_static(&context, "contextWindow", &window)?;
        let prototype = js.get_static(&object, "prototype")?;
        js.call_static(&object, "setPrototypeOf", &[context.clone(), prototype.clone()])?;
        js.set_static(&record, "context", &context)?;
        js.set_static(&record, "inputModalities", &array_copy(js, modalities)?)?;
        for key in ["outputModalities", "nativeTools"] {
            if !js.is_undefined(&js.get_static(&info, key)?) {
                js.set(&record, key, &array_copy(js, js.get_static(&info, key)?)?)?;
            }
        }
        js.call_static(&object, "setPrototypeOf", &[record.clone(), prototype])?;
        self.hook("deepFreeze", js.global_call("structuredClone", &[record])?)
    }

    fn project(&self, options: J::Value, adapter: J::Value, lookup: J::Value) -> JsResult<J> {
        let js = self.js;
        let project = js.function5(move |[hooks, adapter, lookup, message, _]| {
            Metadata { js, hooks }.project_message(message, &adapter, &lookup)
        })?;
        let project = js.bind_private(&project, &[js.undefined(), self.hooks.clone(), adapter, lookup])?;
        let source = js.get_static(&options, "messages")?;
        let messages = js.call(&source, "map", &[project])?;
        if unchanged(js, &source, &messages)? {
            return Ok(options);
        }
        let result = js.object()?;
        js.spread(&result, options)?;
        js.set_static(&result, "messages", &messages)?;
        Ok(result)
    }

    fn project_message(&self, message: J::Value, adapter: &J::Value, lookup: &J::Value) -> JsResult<J> {
        let js = self.js;
        let source = js.get_static(&message, "source")?;
        let replay = has_replay(
            js.equal(&js.get_static(&message, "role")?, &js.string("assistant")),
            || {
                js.get_static(&source, "kind")
                    .map(|kind| js.equal(&kind, &js.string("model")))
            },
            || {
                js.get_static(&source, "replayState")
                    .map(|state| !js.is_undefined(&state))
            },
        )?;
        if !replay {
            return Ok(message);
        }
        let origin = js.invoke(lookup, &js.undefined(), &[js.get_static(&source, "provider")?])?;
        if !matches!(projection(js.equal(&origin, adapter)), Projection::Strip) {
            return Ok(message);
        }
        let result = js.object()?;
        js.spread(&result, message)?;
        let model = js.record_static(&[
            ("kind", js.string("model")),
            ("provider", js.get_static(&source, "provider")?),
            ("model", js.get_static(&source, "model")?),
        ])?;
        js.set_static(&result, "source", &model)?;
        self.hook("freezeMessage", result)
    }
}

fn copy_properties<J: Js>(js: J, object: &J::Value, source: &J::Value) -> JsResult<J> {
    // A null prototype makes assignment define data properties even for
    // "__proto__" and names with setters on Object.prototype.
    let target = js.call_static(object, "create", &[js.null()])?;
    js.call_static(object, "assign", &[target, source.clone()])
}

/// Whether every projected message is the source message at the same index, stopping at the first
/// replacement like `Array.prototype.every`.
fn unchanged<J: Js>(js: J, source: &J::Value, messages: &J::Value) -> JsResult<J, bool> {
    for (index, message) in js.elements(messages)?.iter().enumerate() {
        if !js.equal(message, &js.get(source, &index.to_string())?) {
            return Ok(false);
        }
    }
    Ok(true)
}
