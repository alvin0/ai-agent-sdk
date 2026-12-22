//! a2a client helpers: Agent Card and endpoint validation, the bounded endpoint fetch,
//! link option snapshots, client factories and the streaming send reducer.

use super::surface::{byte_length, cleanup_failure, endpoint_url, number_text, positive_integer};
use super::{Js, JsResult};
use crate::js_glue::{
    Type,
    callback::bind_callback,
    promise::{Scope, promise},
};

const DEFAULT_RESPONSE_BYTES: f64 = 1_048_576.0;
const DEFAULT_TRANSPORT_BYTES: f64 = 16_777_216.0;
const NO_DEADLINE_MS: f64 = 2_147_483_647.0;

pub(super) fn dispatch<J: Js>(js: J, action: &str, inputs: &J::Value, hooks: &J::Value) -> JsResult<J> {
    let input = |index: &'static str| js.get_static(inputs, index);
    match action {
        "validateAgentCard" => validate_card(js, &input("0")?, &input("1")?),
        "snapshotLinkOptions" => snapshot_link(js, &input("0")?, hooks),
        "validateEndpoint" => validate_endpoint(js, input("0")?, &input("1")?),
        "endpointFetch" => endpoint_fetch(js, input("0")?, input("1")?, hooks),
        "unlinkReport" => {
            let (status, error) = (input("0")?, input("2")?);
            let failed = js.text(&status).as_deref() == Some("failed");
            let error = if js.is_undefined(&error) && failed {
                let parts = ["A2A_UNLINK_FAILED", "a2a-unlink", "A2A link removal failed"].map(|part| js.string(part));
                cleanup_failure(js, hooks, parts)?
            } else {
                error
            };
            report(js, ("alreadyUnlinked", status, input("1")?), error)
        }
        "defaultFactory" => default_factory(js, &input("0")?, hooks),
        "sendStreaming" => send_streaming(js, inputs.clone(), hooks.clone()),
        _ => super::surface_server::dispatch(js, action, inputs, hooks),
    }
}

/// A frozen `{ status, <flag>, error? }` cleanup report.
pub(super) fn report<J: Js>(js: J, (flag, status, value): (&str, J::Value, J::Value), error: J::Value) -> JsResult<J> {
    let report = js.record(&[("status", status), (flag, value)])?;
    if !js.is_undefined(&error) {
        js.define(&report, "error", &error)?;
    }
    js.call(&js.global_value("Object")?, "freeze", &[report])
}

fn option_or<J: Js>(js: J, options: &J::Value, key: &str, fallback: f64) -> JsResult<J> {
    let value = js.get(options, key)?;
    let value = if js.nullish(&value) { js.number(fallback) } else { value };
    positive_integer(js, value, &js.string(key))
}

fn limit_error<J: Js>(js: J, (prefix, suffix): (&str, &str), limit: &J::Value) -> JsResult<J, J::Error> {
    Ok(js.error("Error", &format!("{prefix}{}{suffix}", number_text(js, limit)?)))
}

fn validate_card<J: Js>(js: J, card: &J::Value, options: &J::Value) -> JsResult<J> {
    let max = option_or(js, options, "maxResponseBytes", DEFAULT_RESPONSE_BYTES)?;
    let size = js.numeric(&byte_length(js, card.clone(), true)?).unwrap_or_default();
    if size > js.numeric(&max).unwrap_or_default() {
        let message = format!("A2A Agent Card exceeds the {}-byte limit", number_text(js, &max)?);
        return Err(js.error("RangeError", &message));
    }
    let interfaces = js.elements(&js.get(card, "supportedInterfaces")?)?;
    if interfaces.is_empty() {
        return Err(js.error("TypeError", "A2A Agent Card must advertise at least one interface"));
    }
    for item in interfaces {
        validate_endpoint(js, js.get(&item, "url")?, options)?;
    }
    Ok(js.undefined())
}

fn validate_endpoint<J: Js>(js: J, value: J::Value, options: &J::Value) -> JsResult<J> {
    let checks = js.record(&[
        ("requireHttps", js.get(options, "requireHttps")?),
        ("allowedOrigins", js.get(options, "allowedOrigins")?),
        ("allowPrivateNetwork", js.get(options, "allowPrivateNetwork")?),
    ])?;
    let url = endpoint_url(js, js.new_instance("URL", &[value])?, &checks, js.string("endpoint"))?;
    let validate = js.get(options, "validateEndpoint")?;
    if !js.nullish(&validate) {
        js.invoke(
            &validate,
            options,
            &[js.new_instance("URL", std::slice::from_ref(&url))?],
        )?;
    }
    Ok(url)
}

fn frozen<J: Js>(js: J, value: J::Value) -> JsResult<J> {
    js.call(&js.global_value("Object")?, "freeze", &[value])
}

fn snapshot_link<J: Js>(js: J, options: &J::Value, hooks: &J::Value) -> JsResult<J> {
    let output = js.object()?;
    js.spread(&output, options.clone())?;
    for name in ["allowedOrigins", "acceptedOutputModes"] {
        let value = js.get(options, name)?;
        if !js.is_undefined(&value) {
            js.set(&output, name, &frozen(js, js.array(&js.elements(&value)?)?)?)?;
        }
    }
    for name in ["serviceParameters", "agentCard"] {
        let value = js.get(options, name)?;
        if !js.is_undefined(&value) {
            js.set(&output, name, &js.call(hooks, "detachedFrozen", &[value])?)?;
        }
    }
    frozen(js, output)
}

fn endpoint_fetch<J: Js>(js: J, base: J::Value, options: J::Value, hooks: &J::Value) -> JsResult<J> {
    if js.type_of(&base) != Type::Function {
        return Err(js.error("TypeError", "A2A endpoint resolution requires fetch"));
    }
    let state = js.record(&[
        ("base", base),
        (
            "maxBytes",
            option_or(js, &options, "maxTransportBytes", DEFAULT_TRANSPORT_BYTES)?,
        ),
        ("timeoutMs", option_or(js, &options, "timeoutMs", NO_DEADLINE_MS)?),
        (
            "teardownTimeoutMs",
            option_or(js, &options, "teardownTimeoutMs", 30_000.0)?,
        ),
        ("options", options),
        ("hooks", hooks.clone()),
    ])?;
    bind_callback(js, &state, move |[state, input, init]| {
        promise(js, move |scope| async move {
            fetch_endpoint(js, &scope, &state, [input, init]).await
        })
    })
}

async fn fetch_endpoint<J: Js>(js: J, scope: &Scope<J>, state: &J::Value, [input, init]: [J::Value; 2]) -> JsResult<J> {
    let options = js.get(state, "options")?;
    let hooks = js.get(state, "hooks")?;
    let plain = js.type_of(&input) == Type::String || js.is_instance(&input, &js.global_value("URL")?)?;
    let value = if plain {
        js.call(&input, "toString", &[])?
    } else {
        js.get(&input, "url")?
    };
    validate_endpoint(js, value, &options)?;
    let mut parent = js.opt_get(&init, "signal")?;
    if js.nullish(&parent) {
        parent = js.undefined();
    }
    let deadline = js.call(&hooks, "createA2AScope", &[js.get(state, "timeoutMs")?, parent])?;
    let response = js.record(&[])?;
    let result = guarded_fetch(js, scope, state, [deadline.clone(), response.clone(), input, init]).await;
    let Err(error) = result else { return result };
    js.call(&deadline, "dispose", &[])?;
    cancel_body(js, scope, &js.get(&response, "value")?, state).await?;
    Err(error)
}

async fn guarded_fetch<J: Js>(js: J, scope: &Scope<J>, state: &J::Value, values: [J::Value; 4]) -> JsResult<J> {
    let [deadline, holder, input, init] = values;
    let (deadline, holder) = (&deadline, &holder);
    let options = js.get(state, "options")?;
    let hooks = js.get(state, "hooks")?;
    let checker = bind_callback(js, &options, move |[options, value, _]| {
        validate_endpoint(js, js.call(&value, "toString", &[])?, &options)
    })?;
    let redirects = !js.equal(&js.get(&options, "allowRedirects")?, &js.boolean(false));
    let settings = js.record(&[
        ("signal", js.get(deadline, "signal")?),
        ("allowRedirects", js.boolean(redirects)),
        ("teardownTimeoutMs", js.get(state, "teardownTimeoutMs")?),
        ("validateEndpoint", checker),
    ])?;
    let pending = js.call(
        &hooks,
        "fetchA2AEndpoint",
        &[js.get(state, "base")?, input, init, settings],
    );
    let response = scope.wait_result(pending).await?;
    js.set(holder, "value", &response)?;
    let url = js.get(&response, "url")?;
    if !js.text(&url).unwrap_or_default().is_empty() {
        validate_endpoint(js, url, &options)?;
    }
    let length = js.call(&js.get(&response, "headers")?, "get", &[js.string("content-length")])?;
    let declared = js
        .numeric(&js.invoke(&js.global_value("Number")?, &js.undefined(), &[length])?)
        .unwrap_or(f64::NAN);
    let max = js.get(state, "maxBytes")?;
    if declared.is_finite() && declared > js.numeric(&max).unwrap_or_default() {
        return Err(limit_error(
            js,
            ("A2A HTTP response exceeds the ", "-byte limit"),
            &max,
        )?);
    }
    let args = [response, max, deadline.clone(), js.get(state, "teardownTimeoutMs")?];
    js.call(&hooks, "boundedA2AResponse", &args)
}

async fn cancel_body<J: Js>(js: J, scope: &Scope<J>, response: &J::Value, state: &J::Value) -> JsResult<J, ()> {
    let body = js.opt_get(response, "body")?;
    if js.nullish(&body) || js.truthy(&js.get(&body, "locked")?) {
        return Ok(());
    }
    let cancelled = js.call(&body, "cancel", &[])?;
    let quiet = js.call(&cancelled, "catch", &[js.function(move |_| Ok(js.undefined()))?])?;
    let hooks = js.get(state, "hooks")?;
    let waited = js.call(
        &hooks,
        "waitForSettlement",
        &[quiet, js.get(state, "teardownTimeoutMs")?],
    );
    scope.wait_result(waited).await?;
    Ok(())
}

fn default_factory<J: Js>(js: J, options: &J::Value, hooks: &J::Value) -> JsResult<J> {
    let fetch = js.get(options, "fetch")?;
    let mut legacy = js.get(options, "legacyCompat")?;
    if js.nullish(&legacy) {
        legacy = js.boolean(false);
    }
    let transport = js.object()?;
    if !js.is_undefined(&fetch) {
        js.set(&transport, "fetchImpl", &fetch)?;
    }
    js.set(&transport, "legacyCompat", &js.record(&[("enabled", legacy.clone())])?)?;
    let rpc = js.construct(&js.get(hooks, "RustJsonRpcFactory")?, &[fetch, legacy])?;
    let rest = js.construct(&js.get(hooks, "RestTransportFactory")?, &[transport])?;
    let config = js.record(&[("transports", js.array(&[rpc, rest])?)])?;
    js.construct(&js.get(hooks, "ClientFactory")?, &[config])
}

fn send_streaming<J: Js>(js: J, inputs: J::Value, hooks: J::Value) -> JsResult<J> {
    let limits = js.get_static(&inputs, "3")?;
    let bound = |name| -> JsResult<J, f64> { Ok(js.numeric(&js.get(&limits, name)?).unwrap_or_default()) };
    let reducer = crate::a2a::Stream::new(bound("maxStreamEvents")?, bound("maxStreamBytes")?);
    super::surface_stream::run(js, inputs, &js.get_static(&hooks, "drainStream")?, reducer)
}
