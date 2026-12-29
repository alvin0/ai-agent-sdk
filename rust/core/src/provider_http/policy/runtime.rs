use super::{Fault, Host, string};
use serde_json::{Map, Value, json};

#[cfg(feature = "js-glue")]
const METHODS: &[&str] = &[
    "discoverModels",
    "fetch",
    "describeModel",
    "errorCode",
    "requestLogger",
    "responseLogger",
    "transformRequest",
];

#[cfg(feature = "js-glue")]
pub(crate) const OPTIONS: &[(&str, &str)] = &[
    ("allowInsecureHttp", "raw"),
    ("path", "captured"),
    ("models", "json"),
    ("dialect", "json"),
    ("fetch", "captured"),
    ("headers", "captured"),
    ("query", "captured"),
    ("body", "json"),
    ("transformRequest", "captured"),
    ("catalogTtlMs", "raw"),
    ("catalogStaleTtlMs", "raw"),
    ("catalogFailureBackoffMs", "raw"),
    ("maxCatalogModels", "raw"),
    ("maxCatalogBytes", "raw"),
    ("describeModel", "captured"),
    ("defaultMaxTokens", "raw"),
    ("defaultContextWindow", "raw"),
    ("streamIdleTimeoutMs", "raw"),
    ("requestTimeoutMs", "raw"),
    ("maxRequestBytes", "raw"),
    ("maxResponseBytes", "raw"),
    ("maxResponseChunks", "raw"),
    ("maxSseEvents", "raw"),
    ("maxSseEventChars", "raw"),
    ("maxErrorBodyBytes", "raw"),
    ("requestLoggerTimeoutMs", "raw"),
    ("retryPolicy", "json"),
    ("errorCode", "captured"),
    ("baseHeaders", "transport"),
    ("requestLogger", "captured"),
    ("responseLogger", "captured"),
    ("discoverModels", "captured"),
];

pub(super) fn dispatch(operation: &str, input: &Value, host: &mut Host<'_>) -> Result<Value, Fault> {
    match operation {
        "runtimeAuth" => capture_auth(input, host),
        "runtimeQuery" => validate_query(input),
        "runtimeProtocol" => protocol(host),
        _ => Err(Fault::type_error("Unknown runtime HTTP provider operation")),
    }
}

fn field(host: &mut Host<'_>, key: &str, mode: &str) -> Result<Value, Fault> {
    host.call("field", json!([key, mode]))
}

fn capture_fields<'a>(
    host: &mut Host<'_>,
    fields: impl IntoIterator<Item = (&'a str, &'a str)>,
) -> Result<Map<String, Value>, Fault> {
    let spec: Vec<_> = fields.into_iter().collect();
    let reply = host.call("fields", json!(spec))?;
    let values = reply
        .as_array()
        .filter(|values| values.len() == spec.len())
        .ok_or_else(|| Fault::type_error("Invalid captured fields"))?;
    Ok(spec
        .into_iter()
        .zip(values)
        .map(|((key, _), value)| (key.into(), value.clone()))
        .collect())
}

#[cfg(feature = "js-glue")]
pub(crate) const REQUIRED: [(&str, &str); 4] = [
    ("displayName", "identifier"),
    ("baseUrl", "url"),
    ("protocol", "protocol"),
    ("auth", "auth"),
];

#[cfg(feature = "js-glue")]
pub(crate) fn methods() -> impl Iterator<Item = (&'static str, &'static str)> {
    METHODS
        .iter()
        .map(|key| (*key, "method"))
        .chain([("headers", "endpoint"), ("query", "query"), ("path", "path")])
}

#[cfg(feature = "js-glue")]
pub(crate) fn data_fields() -> impl Iterator<Item = (&'static str, &'static str)> {
    OPTIONS.iter().copied().filter(|(_, mode)| *mode != "captured")
}

/// Ordered capture and publication of a detached HTTP adapter.
#[cfg(feature = "js-glue")]
#[derive(serde::Serialize)]
pub(crate) struct Installation {
    required: Vec<&'static str>,
    callbacks: &'static [&'static str],
    data: Vec<&'static str>,
    plain: Vec<&'static str>,
    publish: Vec<&'static str>,
}

/// Callbacks are captured in declaration order, independently of output order.
#[cfg(feature = "js-glue")]
pub(crate) fn installation() -> Installation {
    Installation {
        required: REQUIRED.iter().map(|(key, _)| *key).collect(),
        callbacks: METHODS,
        data: methods()
            .filter(|(_, mode)| *mode != "method")
            .chain(data_fields())
            .map(|(key, _)| key)
            .collect(),
        plain: data_fields()
            .filter(|(_, mode)| *mode == "raw")
            .map(|(key, _)| key)
            .collect(),
        publish: OPTIONS.iter().map(|(key, _)| *key).collect(),
    }
}

/// Validation needed after a data descriptor has been captured.
#[cfg(feature = "js-glue")]
pub(crate) fn validation(name: &str) -> Option<(&'static str, &'static str)> {
    REQUIRED
        .into_iter()
        .chain(methods())
        .chain(data_fields())
        .find(|(key, _)| *key == name)
}

fn capture_auth(input: &Value, host: &mut Host<'_>) -> Result<Value, Fault> {
    let mut result = Map::new();
    let kind = string(Some(input));
    let fields = match kind {
        "none" => &[][..],
        "bearer" => &[("token", "credential"), ("label", "optional")],
        "header" => &[("name", "header"), ("value", "credential"), ("label", "optional")],
        "query" => &[("name", "query param"), ("value", "credential"), ("label", "optional")],
        "dynamic" => &[("resolve", "dynamic")],
        _ => return Err(Fault::sdk("HTTP_HEADER_INVALID", "Runtime HTTP auth is invalid")),
    };
    for (key, mode) in fields {
        let value = field(host, key, mode)?;
        if !value.is_null() {
            result.insert((*key).into(), value);
        }
    }
    Ok(Value::Object(result))
}

fn validate_query(input: &Value) -> Result<Value, Fault> {
    let fields = input
        .as_object()
        .ok_or_else(|| Fault::sdk("HTTP_QUERY_INVALID", "Runtime HTTP query must be a record"))?;
    if fields.values().any(|value| !value.is_string()) {
        return Err(Fault::sdk(
            "HTTP_QUERY_INVALID",
            "Runtime HTTP query values must be strings",
        ));
    }
    Ok(Value::Null)
}

fn protocol(host: &mut Host<'_>) -> Result<Value, Fault> {
    if host.call("marker", Value::Null)? != Value::Bool(true) {
        return Err(Fault::type_error("unsupported protocol marker"));
    }
    let mut fields = capture_fields(
        host,
        [
            ("endpointPath", "method"),
            ("protocolHeaders", "optionalMethod"),
            ("serialize", "method"),
            ("translate", "translate"),
            ("id", "raw"),
            ("defaultDialect", "raw"),
        ],
    )?;
    fields.retain(|_, value| !value.is_null());
    Ok(Value::Object(fields))
}
