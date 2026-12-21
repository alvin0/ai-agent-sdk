mod auth;
mod copilot;
pub(in crate::js_glue::provider) use copilot::install_copilot;

use super::{
    super::values::{
        Handles, capture, entries, fields, freeze, from_entries, identifier, is_array, json_value, own_data, plain,
        policy,
    },
    BODY_SERIALIZER, marker_value, preserve_codec, preserve_marker,
    snapshot::snapshot,
};
use crate::{
    js_glue::{Js, JsResult, Type, callback::bind_shared, promise::promise},
    provider_http::bounded_body::within_runtime_bounds,
};
use serde_json::{Value, json};

pub(in crate::js_glue::provider) fn create<J: Js>(
    js: J,
    [options, _, _]: [J::Value; 3],
    hooks: &J::Value,
) -> JsResult<J> {
    if let Some(install) = super::super::copilot_install::take(js, &options) {
        return super::super::copilot_install::create(js, hooks, Runtime { js, hooks }.copilot(install.fields)?);
    }
    let config = validate_provider(js, options, hooks)?;
    js.call_static(hooks, "createHttpProvider", &[config])
}

pub(in crate::js_glue::provider) fn validate_provider<J: Js>(
    js: J,
    options: J::Value,
    hooks: &J::Value,
) -> JsResult<J> {
    plain(js, &options, "runtime HTTP provider options")?;
    let capture = Runtime { js, hooks };
    let mut values = Handles::new(js)?;
    let mut base = js.undefined();
    let output = policy((js, hooks), "runtimeProvider", &Value::Null, |_, spec| {
        let mut result = Vec::new();
        for row in spec.as_array().into_iter().flatten() {
            let (key, mode) = field(row);
            let value = capture.option(&options, &mut base, (key, mode))?;
            result.push(values.optional(value)?);
        }
        Ok(Value::Array(result))
    })?;
    fields(js, &output, &values)
}

struct Runtime<'a, J: Js> {
    js: J,
    hooks: &'a J::Value,
}

impl<J: Js> Runtime<'_, J> {
    fn option(&self, source: &J::Value, base: &mut J::Value, (key, mode): (&str, &str)) -> JsResult<J> {
        let js = self.js;
        let required = matches!(mode, "identifier" | "url" | "protocol" | "auth");
        if mode == "method" {
            let method = capture(js, source, js.string(key), false)?;
            return if key == "discoverModels" && !js.is_undefined(&method) {
                self.discovery(method)
            } else {
                Ok(method)
            };
        }
        let value = own_data(js, source, js.string(key), required)?;
        if !required && js.is_undefined(&value) {
            return Ok(value);
        }
        if matches!(mode, "endpoint" | "query") {
            return self.capture_layer(source, value, mode);
        }
        self.validate(base, (key, mode), value)
    }

    fn validate(&self, base: &mut J::Value, (key, mode): (&str, &str), value: J::Value) -> JsResult<J> {
        let js = self.js;
        match mode {
            "identifier" => self.identifier(value, 256.0, key),
            "url" => {
                *base = capture_url(js, value)?;
                js.get_static(base, "href")
            }
            "protocol" => self.protocol(value),
            "auth" => self.auth_schemes(value, base),
            "path" => self.identifier(value, 2048.0, key),
            "json" => js.get(
                &snapshot(js, self.hooks, js.record(&[(key, value)])?, runtime_limits())?,
                key,
            ),
            "transport" => headers(js, self.hooks, value, "transport"),
            _ => Ok(value),
        }
    }

    fn capture_layer(&self, source: &J::Value, value: J::Value, mode: &str) -> JsResult<J> {
        let js = self.js;
        let query = mode == "query";
        if js.type_of(&value) != Type::Function {
            return layer(js, self.hooks, value, query);
        }
        let hooks = self.hooks.clone();
        let source = source.clone();
        js.function(move |[context, _, _]| {
            let result = if query {
                js.invoke(&value, &source, &[])?
            } else {
                js.invoke(&value, &source, &[context])?
            };
            layer(js, &hooks, result, query)
        })
    }

    fn identifier(&self, value: J::Value, len: f64, label: &str) -> JsResult<J> {
        identifier(self.js, self.hooks, [value, self.js.number(len), self.js.string(label)])
    }

    fn protocol(&self, value: J::Value) -> JsResult<J> {
        let js = self.js;
        let defined = js.call_static(self.hooks, "isDefinedProtocol", std::slice::from_ref(&value))?;
        if js.truthy(&defined) {
            return self.bound_protocol(value);
        }
        let result = self
            .capture_protocol(&value)
            .and_then(|value| self.bound_protocol(value));
        result.or_else(|error| {
            let cause = js.caught(error)?;
            Err(self.sdk_error(
                "Runtime HTTP protocol is incompatible",
                "HTTP_PROTOCOL_API_UNSUPPORTED",
                Some(cause),
            )?)
        })
    }

    fn capture_protocol(&self, source: &J::Value) -> JsResult<J> {
        let js = self.js;
        plain(js, source, "runtime wire protocol")?;
        let mut values = Handles::new(js)?;
        let output = policy((js, self.hooks), "runtimeProtocol", &Value::Null, |effect, spec| {
            let read = |key| own_data(js, source, js.string(key), true);
            if effect == "marker" {
                let marked = js.equal(&read("kind")?, &js.string("http-wire-protocol"))
                    && js.equal(&read("apiVersion")?, &js.number(1.0));
                return Ok(json!(marked));
            }
            capture_protocol_fields(js, source, &spec, &mut values)
        })?;
        js.call_static(self.hooks, "defineWireProtocol", &[fields(js, &output, &values)?])
    }

    fn bound_protocol(&self, protocol: J::Value) -> JsResult<J> {
        let js = self.js;
        let original = js.get_static(&protocol, "serialize")?;
        let raw = marker_value(js, &original, BODY_SERIALIZER)?;
        let owner = js.array(&[protocol.clone(), self.hooks.clone(), raw.clone()])?;
        let serialize = bind_shared(js, "wire.serialize", &owner, |js, [owner, request, dialect]| {
            let protocol = js.get_static(&owner, "0")?;
            let hooks = js.get_static(&owner, "1")?;
            let body = js.call_static(&protocol, "serialize", &[request.clone(), dialect])?;
            let max = runtime_request_limit(js, &request, &hooks)?;
            js.call_static(&hooks, "snapshotWireBody", &[body, max])
        })?;
        if js.type_of(&raw) == Type::Function {
            self.attach_bounded_serializer(&serialize, &owner)?;
        }
        super::frozen_overlay(js, protocol, js.record_static(&[("serialize", serialize)])?)
    }

    fn attach_bounded_serializer(&self, target: &J::Value, owner: &J::Value) -> JsResult<J, ()> {
        let js = self.js;
        let value = bind_shared(js, "wire.serializeBody", owner, |js, [owner, request, dialect]| {
            let protocol = js.get_static(&owner, "0")?;
            let hooks = js.get_static(&owner, "1")?;
            let raw = js.get_static(&owner, "2")?;
            let body = js.invoke(&raw, &protocol, &[request.clone(), dialect])?;
            let max = runtime_request_limit(js, &request, &hooks)?;
            let measured = js.numeric(&max).filter(|limit| limit.is_finite() && *limit >= 0.0);
            if let Some(limit) = measured
                && js.text(&body).is_some_and(|body| within_runtime_bounds(&body, limit))
            {
                return Ok(body);
            }
            let parsed = js.parse(body)?;
            let validated = js.call_static(&hooks, "snapshotWireBody", &[parsed, max])?;
            js.stringify(validated)
        })?;
        let marker = js.call(&js.global_value("Symbol")?, "for", &[js.string(BODY_SERIALIZER)])?;
        js.call(
            &js.global_value("Object")?,
            "defineProperty",
            &[target.clone(), marker, js.record_static(&[("value", value)])?],
        )?;
        Ok(())
    }

    fn discovery(&self, discover: J::Value) -> JsResult<J> {
        let js = self.js;
        let no_signal = default_signal(js, self.hooks)?;
        let owner = js.array(&[discover, no_signal])?;
        bind_shared(js, "wire.discover", &owner, |js, [owner, input, _]| {
            let invocation = discovery_call(js, &js.get_static(&owner, "0")?, &input, &js.get_static(&owner, "1")?);
            promise(js, |_| async move { invocation })
        })
    }

    fn sdk_error(&self, message: &str, code: &str, cause: Option<J::Value>) -> JsResult<J, J::Error> {
        let js = self.js;
        let mut args = vec![js.string(message), js.string(code)];
        if let Some(cause) = cause {
            args.push(js.record_static(&[("cause", cause)])?);
        }
        Ok(js.throw(js.construct(&js.get_static(self.hooks, "AgentSdkError")?, &args)?))
    }
}

fn runtime_request_limit<J: Js>(js: J, request: &J::Value, hooks: &J::Value) -> JsResult<J> {
    let max = js.get(&js.get_static(request, "connection")?, "maxRequestBytes")?;
    if js.nullish(&max) {
        js.get_static(hooks, "maxRequestBytes")
    } else {
        Ok(max)
    }
}

fn capture_protocol_fields<J: Js>(
    js: J,
    source: &J::Value,
    spec: &Value,
    values: &mut Handles<J>,
) -> JsResult<J, Value> {
    let mut result = Vec::new();
    for row in spec.as_array().into_iter().flatten() {
        let (key, mode) = field(row);
        let value = if mode == "raw" {
            own_data(js, source, js.string(key), true)?
        } else {
            let method = capture(js, source, js.string(key), mode != "optionalMethod")?;
            if mode == "translate" {
                preserve_codec(js, &own_data(js, source, js.string(key), true)?, &method)?;
            } else if key == "serialize" {
                let original = own_data(js, source, js.string(key), true)?;
                preserve_marker(js, (&original, &method), BODY_SERIALIZER)?;
            }
            method
        };
        result.push(if mode == "optionalMethod" {
            values.optional(value)?
        } else {
            values.put(value)?
        });
    }
    Ok(Value::Array(result))
}

fn discovery_call<J: Js>(js: J, discover: &J::Value, input: &J::Value, no_signal: &J::Value) -> JsResult<J> {
    let provider = js.get_static(input, "provider")?;
    let base_url = js.new_instance("URL", &[js.get_static(input, "baseUrl")?])?;
    let headers = js.get_static(input, "headers")?;
    let signal = js.get_static(input, "signal")?;
    let forwarded = js.record_static(&[
        ("provider", if js.nullish(&provider) { js.string("") } else { provider }),
        ("baseUrl", base_url),
        ("headers", headers),
        ("signal", if js.nullish(&signal) { no_signal.clone() } else { signal }),
    ])?;
    if !js.is_undefined(&js.get_static(input, "context")?) {
        js.set_static(&forwarded, "context", &js.get_static(input, "context")?)?;
    }
    js.invoke(discover, &js.undefined(), &[forwarded])
}

fn capture_url<J: Js>(js: J, value: J::Value) -> JsResult<J> {
    let url = js.global_value("URL")?;
    let value = if js.is_instance(&value, &url)? {
        js.get_static(&value, "href")?
    } else if js.type_of(&value) == Type::String {
        value
    } else {
        return Err(js.error("TypeError", "baseUrl must be an absolute URL or URL string"));
    };
    js.construct(&url, &[value])
}

fn default_signal<J: Js>(js: J, hooks: &J::Value) -> JsResult<J> {
    let mut signal = js.get_static(hooks, "neverAborted")?;
    if js.is_undefined(&signal) {
        signal = js.get(&js.new_instance("AbortController", &[])?, "signal")?;
        js.set_static(hooks, "neverAborted", &signal)?;
    }
    Ok(signal)
}

fn headers<J: Js>(js: J, hooks: &J::Value, value: J::Value, name: &str) -> JsResult<J> {
    let layer = js.record_static(&[("layer", js.string(name)), ("headers", value)])?;
    let merged = js.call_static(hooks, "mergeHeaderLayers", &[js.array(&[layer])?])?;
    js.get_static(&merged, "headers")
}

fn layer<J: Js>(js: J, hooks: &J::Value, value: J::Value, query: bool) -> JsResult<J> {
    if !query {
        return headers(js, hooks, value, "endpoint");
    }
    let wrapped = snapshot(js, hooks, js.record_static(&[("query", value)])?, runtime_limits())?;
    let query = js.get_static(&wrapped, "query")?;
    policy((js, hooks), "runtimeQuery", &json_value(js, query.clone())?, |_, _| {
        Ok(Value::Null)
    })?;
    let mut retained = Vec::new();
    for entry in entries(js, query)? {
        if !js.equal(&js.get_static(&entry, "0")?, &js.string("__proto__")) {
            retained.push(entry);
        }
    }
    freeze(js, from_entries(js, &retained)?)
}

fn field(row: &Value) -> (&str, &str) {
    let text = |index| row.get(index).and_then(Value::as_str).unwrap_or_default();
    (text(0), text(1))
}

fn runtime_limits() -> Value {
    json!({
        "maxDepth": 16, "maxNodes": 16384, "maxObjectFields": 4096,
        "maxArrayItems": 4096, "maxKeyBytes": 1024, "maxBytes": 4 * 1024 * 1024,
    })
}
