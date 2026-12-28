//! provider-http boundary data: foreign failure normalization, wire-body snapshots, SSE
//! limits and model context policies.

use super::values::is_array;
use crate::js_glue::{Js, JsResult, Type, callback::bind_callback};

const FAILURE_FIELDS: [&str; 5] = ["message", "code", "status", "providerRetryAfterMs", "requestId"];

pub(super) fn dispatch<J: Js>(js: J, action: &str, inputs: &J::Value, hooks: &J::Value) -> JsResult<J> {
    let input = |index: &'static str| js.get_static(inputs, index);
    match action {
        "failure" => failure(js, input("0")?, input("1")?, hooks),
        "wireBody" => wire_body(js, input("0")?, input("1")?, hooks),
        "sseLimits" => sse_limits(js, input("0")?, input("1")?, hooks),
        "contextPolicy" => {
            let args = [input("0")?, input("1")?, input("2")?, input("3")?];
            apply_context(js, hooks, args)
        }
        "contextPolicyFactory" => context_factory(js, [input("0")?, input("1")?, input("2")?], hooks),
        _ => super::http_surface_merge::dispatch(js, action, inputs, hooks),
    }
}

/// An own property descriptor; a proxy that throws reads as an empty descriptor.
fn probe<J: Js>(js: J, source: &J::Value, field: &str) -> JsResult<J> {
    let args = [source.clone(), js.string(field)];
    match js.call(&js.global_value("Object")?, "getOwnPropertyDescriptor", &args) {
        Ok(descriptor) => Ok(descriptor),
        Err(thrown) => {
            js.caught(thrown)?;
            js.object()
        }
    }
}

fn scalar<J: Js>(js: J, value: J::Value) -> J::Value {
    match js.type_of(&value) {
        Type::Undefined | Type::String | Type::Number => value,
        _ => js.null(),
    }
}

fn is_object<J: Js>(js: J, value: &J::Value) -> bool {
    matches!(js.type_of(value), Type::Object | Type::Function)
}

pub(super) fn failure<J: Js>(js: J, value: J::Value, fallback: J::Value, hooks: &J::Value) -> JsResult<J> {
    let (envelope, network) = if is_object(js, &value) {
        envelope(js, &value)?
    } else {
        (js.undefined(), false)
    };
    let facts = js.array(&[envelope, fallback, js.boolean(network)])?;
    let input = super::values::json_value(js, facts)?;
    let output = super::values::policy((js, hooks), "failure", &input, |_, _| Ok(serde_json::Value::Null))?;
    let normalized = super::values::js_value(js, &output)?;
    let options = js.object()?;
    js.copy_except(&options, &normalized, &["message", "code"])?;
    js.set_static(&options, "cause", &value)?;
    let args = [
        js.get_static(&normalized, "message")?,
        js.get_static(&normalized, "code")?,
        options,
    ];
    js.construct(&js.get_static(hooks, "ModelError")?, &args)
}

fn envelope<J: Js>(js: J, value: &J::Value) -> JsResult<J, (J::Value, bool)> {
    let envelope = js.object()?;
    let code = probe(js, value, "code")?;
    let carried = probe(js, value, "failure")?;
    if !js.is_undefined(&code) {
        let mut scalar_code = if js.has(&code, "value")? {
            scalar(js, js.get_static(&code, "value")?)
        } else {
            js.null()
        };
        if js.is_undefined(&scalar_code) {
            scalar_code = js.null();
        }
        js.set_static(&envelope, "code", &scalar_code)?;
    }
    if !js.is_undefined(&carried) {
        let entry = js.get_static(&carried, "value")?;
        let failure = if js.type_of(&entry) == Type::Object && !is_array(js, &entry)? {
            carried_failure(js, &entry)?
        } else {
            js.null()
        };
        js.set_static(&envelope, "failure", &failure)?;
        return Ok((envelope, false));
    }
    if js.type_of(&js.get_static(&envelope, "code")?) != Type::String {
        return Ok((envelope, false));
    }
    let network = match js.is_instance(value, &js.global_value("Error")?) {
        Ok(network) => network,
        Err(thrown) => {
            // A proxy with an inaccessible prototype.
            js.caught(thrown)?;
            false
        }
    };
    Ok((envelope, network))
}

fn carried_failure<J: Js>(js: J, entry: &J::Value) -> JsResult<J> {
    let failure = js.object()?;
    for field in FAILURE_FIELDS {
        let descriptor = probe(js, entry, field)?;
        let value = if js.is_undefined(&descriptor) {
            js.undefined()
        } else if js.has(&descriptor, "value")? {
            scalar(js, js.get_static(&descriptor, "value")?)
        } else {
            js.null()
        };
        js.set(&failure, field, &value)?;
    }
    Ok(failure)
}

fn thenable<J: Js>(js: J, value: &J::Value) -> JsResult<J, bool> {
    if !is_object(js, value) {
        return Ok(false);
    }
    let args = [value.clone(), js.string("then")];
    let descriptor = js.call(&js.global_value("Object")?, "getOwnPropertyDescriptor", &args)?;
    if js.is_undefined(&descriptor) {
        return Ok(false);
    }
    if !js.has(&descriptor, "value")? {
        return Ok(true);
    }
    Ok(js.type_of(&js.get_static(&descriptor, "value")?) == Type::Function)
}

fn model_error<J: Js>(js: J, hooks: &J::Value, (message, code): (&str, &str), cause: Option<J::Value>) -> JsResult<J> {
    let codes = js.get_static(hooks, "codes")?;
    let mut args = vec![js.string(message), js.get(&codes, code)?];
    if let Some(cause) = cause {
        args.push(js.record_static(&[("cause", cause)])?);
    }
    js.construct(&js.get_static(hooks, "ModelError")?, &args)
}

fn wire_body<J: Js>(js: J, value: J::Value, max_bytes: J::Value, hooks: &J::Value) -> JsResult<J> {
    if thenable(js, &value)? {
        let message = (
            "runtime wire protocol serialize() must return synchronously",
            "WIRE_BODY_INVALID",
        );
        return Err(js.throw(model_error(js, hooks, message, None)?));
    }
    let limits = js.record_static(&[
        ("maxDepth", js.number(64.0)),
        ("maxNodes", js.number(200_000.0)),
        ("maxObjectFields", js.number(100_000.0)),
        ("maxArrayItems", js.number(100_000.0)),
        ("maxKeyBytes", js.number(16_384.0)),
        ("maxBytes", max_bytes),
    ])?;
    let error = match js.call_static(hooks, "snapshotJsonObject", &[value, limits]) {
        Ok(snapshot) => return Ok(snapshot),
        Err(thrown) => js.caught(thrown)?,
    };
    let too_large = js.is_instance(&error, &js.global_value("Error")?)?
        && js
            .text(&js.get_static(&error, "message")?)
            .is_some_and(|message| message.contains("byte bound"));
    let message = if too_large {
        ("runtime wire body exceeds maxRequestBytes", "WIRE_BODY_TOO_LARGE")
    } else {
        ("runtime wire body is not bounded JSON", "WIRE_BODY_INVALID")
    };
    Err(js.throw(model_error(js, hooks, message, Some(error))?))
}

pub(super) fn sse_limits<J: Js>(js: J, connection: J::Value, options: J::Value, hooks: &J::Value) -> JsResult<J> {
    let output = sse_bounds(js, connection, &options, hooks)?;
    super::values::freeze(js, super::values::js_value(js, &output)?)
}

pub(super) fn sse_bounds<J: Js>(
    js: J,
    connection: J::Value,
    options: &J::Value,
    hooks: &J::Value,
) -> JsResult<J, serde_json::Value> {
    // The policy is already in this Rust core. Resolve its two effects
    // directly instead of binding JS callbacks that re-enter the same policy.
    super::values::policy((js, hooks), "sseLimits", &serde_json::Value::Null, |kind, key| {
        if kind == "option" {
            return super::transport_config::option(js, &connection, &key);
        }
        let tools = js.opt_get_static(options, "tools")?;
        if js.nullish(&tools) {
            return Ok(serde_json::Value::Bool(false));
        }
        for tool in js.elements(&tools)? {
            let native = js.call_static(hooks, "isNativeToolSchema", std::slice::from_ref(&tool))?;
            if js.truthy(&native) && js.text(&js.get_static(&tool, "name")?).as_deref() == Some("image-generation") {
                return Ok(serde_json::Value::Bool(true));
            }
        }
        Ok(serde_json::Value::Bool(false))
    })
}

fn apply_context<J: Js>(
    js: J,
    hooks: &J::Value,
    [info, policy, configured, provider_override]: [J::Value; 4],
) -> JsResult<J> {
    let model = js.object()?;
    for key in [
        "defaultContextWindow",
        "maxContextWindow",
        "standardPriceInputTokens",
        "contextWindow",
    ] {
        let value = js.opt_get_static(&configured, key)?;
        // Keep invalid numbers distinct from missing values through JSON.
        let value = if js.numeric(&value).is_some_and(|n| !n.is_finite()) {
            js.number(0.0)
        } else {
            value
        };
        js.set_static(&model, key, &value)?;
    }
    let partial = js.record_static(&[("context", js.get_static(&info, "context")?)])?;
    let facts = js.array(&[partial, policy, model, provider_override])?;
    let resolved = js.call_static(hooks, "policy", &[js.string("contextPolicy"), facts])?;
    let context = js.get_static(&resolved, "context")?;
    let output = js.object()?;
    js.copy_except(&output, &info, &["context"])?;
    if !js.is_undefined(&context) {
        js.set_static(&output, "context", &context)?;
    }
    Ok(output)
}

fn context_factory<J: Js>(
    js: J,
    [policies, models, provider_override]: [J::Value; 3],
    hooks: &J::Value,
) -> JsResult<J> {
    let models = if js.nullish(&models) { js.array(&[])? } else { models };
    let clone = |value: J::Value| js.invoke(&js.global_value("structuredClone")?, &js.undefined(), &[value]);
    let state = js.record_static(&[
        ("policies", clone(policies)?),
        ("models", clone(models)?),
        ("override", provider_override),
        ("hooks", hooks.clone()),
    ])?;
    bind_callback(js, &state, move |[state, info, _]| {
        let id = js.get_static(&info, "id")?;
        let policies = js.get_object_static(&state, "policies")?;
        let own = js.call(&js.global_value("Object")?, "hasOwn", &[policies.clone(), id.clone()])?;
        let policy = if js.truthy(&own) {
            js.get(&policies, &js.text(&id).unwrap_or_default())?
        } else {
            js.undefined()
        };
        let mut configured = js.undefined();
        for model in js.elements(&js.get_object_static(&state, "models")?)? {
            if js.equal(&js.get_static(&model, "id")?, &id) {
                configured = model;
                break;
            }
        }
        let hooks = js.get_object_static(&state, "hooks")?;
        apply_context(
            js,
            &hooks,
            [info, policy, configured, js.get_object_static(&state, "override")?],
        )
    })
}
