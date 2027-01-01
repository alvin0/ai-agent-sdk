use super::{Fault, Host, string};
use serde_json::{Value, json};

pub(super) fn dispatch(operation: &str, input: &Value, host: &mut Host<'_>) -> Result<Value, Fault> {
    match operation {
        "requestBody" => request_body(host),
        "requestPath" => Ok(json!([QueryLayer::Route, QueryLayer::Auth])),
        "adapterRequest" => generation_request(input, host),
        "dialect" => dialect(host),
        _ => Err(Fault::type_error("Unknown HTTP request policy operation")),
    }
}

/// The host keeps references to the exact token and extension values. Only
/// presence, acceptance and resource limits participate in selection.
#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct RequestFacts {
    image: Option<bool>,
    document: Option<bool>,
    tokens: Vec<bool>,
    agent_id: bool,
    body: bool,
    image_tool: bool,
    limits: Value,
}

fn generation_request(input: &Value, host: &mut Host<'_>) -> Result<Value, Fault> {
    let facts: RequestFacts =
        serde_json::from_value(input.clone()).map_err(|_| Fault::type_error("Invalid HTTP request facts"))?;
    if let Some(modality) = rejected(&facts) {
        let names = host.call("modalityNames", Value::Null)?;
        return Err(unsupported(&names, modality));
    }
    let mut extras = serde_json::Map::new();
    if let Some(index) = facts.tokens.iter().position(|present| *present) {
        extras.insert("maxTokens".into(), json!(index));
    }
    if facts.agent_id {
        extras.insert("agentId".into(), json!(true));
    }
    if facts.body {
        extras.insert("providerOptionsBody".into(), json!(true));
    }
    let limits = super::configuration::stream_limits(facts.image_tool, Some(&facts.limits), host)?;
    Ok(json!({"fields":extras,"limits":limits}))
}

fn rejected(facts: &RequestFacts) -> Option<&'static str> {
    match (facts.image, facts.document) {
        (Some(false), _) => Some("image"),
        (_, Some(false)) => Some("document"),
        _ => None,
    }
}

fn unsupported(names: &Value, modality: &str) -> Fault {
    let display = string(names.get(0));
    let model = string(names.get(1));
    Fault {
        code: Some("UNSUPPORTED_CONTENT"),
        ..Fault::new(
            "ModelError",
            format!("{display} model \"{model}\" does not accept {modality} input"),
        )
    }
}

/// The same ordered sequence controls body patches and endpoint headers.
#[derive(Clone, Copy)]
pub(in crate::provider_http) struct Overrides<T> {
    pub(in crate::provider_http) route: T,
    pub(in crate::provider_http) model: T,
    pub(in crate::provider_http) agent: T,
}

impl<T> Overrides<T> {
    pub(in crate::provider_http) fn ordered(self) -> [T; 3] {
        [self.route, self.model, self.agent]
    }
}

pub(super) const FIELDS: Overrides<&str> = Overrides {
    route: "route",
    model: "model",
    agent: "agent",
};

fn request_body(host: &mut Host<'_>) -> Result<Value, Fault> {
    let mut body = host.call("serialize", Value::Null)?;
    for layer in FIELDS.ordered() {
        let overrides = host.call("layer", json!(layer))?;
        if !overrides.is_null() {
            body = host.call("merge", json!([body, overrides]))?;
        }
    }
    host.call("transform", body)
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
enum QueryLayer {
    Route,
    Auth,
}

fn dialect(host: &mut Host<'_>) -> Result<Value, Fault> {
    let entries = host.call("entries", Value::Null)?;
    if entries.is_null() {
        return host.call("defaults", Value::Null);
    }
    let entries: Vec<_> = entries
        .as_array()
        .into_iter()
        .flatten()
        .filter(|entry| entry.get(1).is_some_and(|value| !value.is_null()))
        .collect();
    host.call("apply", json!(entries))
}
