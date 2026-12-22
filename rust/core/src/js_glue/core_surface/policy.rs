//! Runtime agent policy capture: lifecycle hook registrations, context sections and the caller's
//! broker, spill, interceptor, turn-hook and usage callbacks, each bound to its receiver.

use super::super::{Js, JsResult, Type, callback::callback_with};
use super::{freeze, hook};

const REGISTRATION_KEYS: [&str; 5] = ["id", "matcher", "timeoutMs", "onFailure", "async"];

/// A method read once from its receiver and invoked on it with the caller's arguments.
fn capture_method<J: Js>(js: J, receiver: &J::Value, key: &str, required: bool) -> JsResult<J> {
    let method = match js.get(receiver, key) {
        Ok(method) => method,
        Err(error) => {
            js.caught(error)?;
            return Err(js.error(
                "TypeError",
                &format!("Runtime policy method '{key}' could not be captured"),
            ));
        }
    };
    if js.is_undefined(&method) && !required {
        return Ok(js.undefined());
    }
    if js.type_of(&method) != Type::Function {
        return Err(js.error("TypeError", &format!("Runtime policy method '{key}' is invalid")));
    }
    let bound = js.record(&[("method", method), ("receiver", receiver.clone())])?;
    callback_with(js, &bound, |js, bound, args| {
        js.invoke(&js.get(&bound, "method")?, &js.get(&bound, "receiver")?, args)
    })
}

fn registration<J: Js>(js: J, source: &J::Value) -> JsResult<J> {
    let fields: Vec<(&str, J::Value)> = REGISTRATION_KEYS
        .iter()
        .map(|key| js.get(source, key).map(|value| (*key, value)))
        .collect::<Result<_, _>>()?;
    let captured = js.record(&[("handler", capture_method(js, source, "handler", true)?)])?;
    for (name, value) in fields {
        if !js.is_undefined(&value) {
            js.define(&captured, name, &value)?;
        }
    }
    freeze(js, captured)
}

/// Captures every source's registration lists before the definition or session is used.
pub(super) fn lifecycle_hooks<J: Js>(js: J, hooks: &J::Value, value: &J::Value) -> JsResult<J> {
    if js.is_undefined(value) {
        return js.object();
    }
    let sources = if js.is_array(value)? {
        js.elements(value)?
    } else {
        vec![value.clone()]
    };
    let names = js.elements(&js.get(hooks, "HOOK_EVENT_NAMES")?)?;
    let mut configs = Vec::new();
    for config in sources {
        let source = hook(js, hooks, "objectValue", &[config])?;
        let config = js.object()?;
        for event in &names {
            let registrations = hook(
                js,
                hooks,
                "ownData",
                &[source.clone(), event.clone(), js.boolean(false)],
            )?;
            if js.is_undefined(&registrations) {
                continue;
            }
            if !js.is_array(&registrations)? {
                return Err(js.error("TypeError", "Lifecycle hook registrations must be an array"));
            }
            let captured = js
                .elements(&registrations)?
                .iter()
                .map(|item| registration(js, item))
                .collect::<Result<Vec<_>, _>>()?;
            js.set(
                &config,
                &js.text(event).unwrap_or_default(),
                &freeze(js, js.array(&captured)?)?,
            )?;
        }
        configs.push(freeze(js, config)?);
    }
    js.record(&[("lifecycleHooks", freeze(js, js.array(&configs)?)?)])
}

/// The `agentCallbacks` option capture for one callback kind.
pub(super) fn callbacks<J: Js>(js: J, hooks: &J::Value, kind: &str, value: J::Value) -> JsResult<J> {
    let method = js.function(move |[input, receiver, _]| {
        let key = js.text(&js.get(&input, "key")?).unwrap_or_default();
        capture_method(js, &receiver, &key, js.truthy(&js.get(&input, "required")?))
    })?;
    let captures = js.record(&[("method", method)])?;
    hook(
        js,
        hooks,
        "compositionOptions",
        &[js.string("agentCallbacks"), value, captures, js.string(kind)],
    )
}

pub(super) fn context_sections<J: Js>(js: J, hooks: &J::Value, value: J::Value) -> JsResult<J> {
    let sections = callbacks(js, hooks, "sections", value)?;
    if js.is_undefined(&sections) {
        return Ok(sections);
    }
    hook(js, hooks, "captureContextSections", &[sections])
}
