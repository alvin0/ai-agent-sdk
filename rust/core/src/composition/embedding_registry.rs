use crate::io::bridge::{PolicyEffect, PolicyResult};
use serde_json::{Value, json};
use std::collections::HashSet;

const INVALID: &str = "EMBEDDING_REGISTRATION_INVALID";
const CONFLICT: &str = "EMBEDDING_ROUTE_CONFLICT";

fn fault(code: &str, message: impl Into<String>) -> Value {
    json!({"code": code, "message": message.into()})
}

pub(super) fn models(host: &mut PolicyEffect<'_>) -> PolicyResult {
    let present = host("modelList", Value::Null)?;
    if present.is_null() {
        return Ok(Value::Null);
    }
    if present != true {
        return Err(fault(INVALID, "embedding adapter model selection must be non-empty"));
    }
    let mut models = Vec::new();
    let mut seen = HashSet::new();
    loop {
        let row = host("nextModel", Value::Null)?;
        if row.is_null() {
            break;
        }
        let model = row
            .get("value")
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty())
            .ok_or_else(|| fault(INVALID, "embedding adapter model ids must be non-empty strings"))?;
        if !seen.insert(model.to_owned()) {
            return Err(fault(INVALID, "embedding adapter model selection must be unique"));
        }
        models.push(model.to_owned());
    }
    Ok(json!(models))
}

pub(super) fn register(input: &Value, host: &mut PolicyEffect<'_>) -> PolicyResult {
    if input.get("replace") == Some(&Value::Bool(true)) && host("disposed", Value::Null)? == true {
        return Err(fault(
            "EMBEDDING_REGISTRATION_DISPOSED",
            "a disposed embedding registration cannot replace its routes",
        ));
    }
    if host("routeList", Value::Null)? != true {
        return Err(fault(
            INVALID,
            "an embedding adapter must register at least one provider route",
        ));
    }
    if host("adapter", Value::Null)? != true {
        return Err(fault(INVALID, "an embedding registration requires an EmbeddingAdapter"));
    }
    let mut names = HashSet::new();
    let mut captured = Vec::new();
    let models = input.get("models").and_then(Value::as_array);
    loop {
        let route = host("nextRoute", Value::Null)?;
        if route.is_null() {
            break;
        }
        let route = route
            .get("value")
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty())
            .ok_or_else(|| {
                fault(
                    INVALID,
                    "embedding adapter provider route names must be non-empty strings",
                )
            })?;
        if !names.insert(route.to_owned()) {
            return Err(fault(
                CONFLICT,
                format!("embedding route \"{route}\" is claimed twice by one registration"),
            ));
        }
        let topology = host("topology", Value::Null)?;
        check_vacancy(&topology, input.get("id"), route, models)?;
        capture_provider(host, route)?;
        captured.push(json!(route));
    }
    let row = json!({"id": input.get("id"), "routes": captured, "models": models});
    let topology = host("topology", Value::Null)?;
    host("commit", replace(topology, row))?;
    Ok(Value::Null)
}

fn capture_provider(host: &mut PolicyEffect<'_>, route: &str) -> PolicyResult {
    let invalid = || {
        fault(
            INVALID,
            format!("embedding adapter metadata for route \"{route}\" must preserve its id and carry a non-empty name"),
        )
    };
    if host("provider", json!(route))? != true || host("providerId", Value::Null)? != route {
        return Err(invalid());
    }
    if host("providerNameType", Value::Null)? != true || host("providerNameLength", Value::Null)? == 0 {
        return Err(invalid());
    }
    host("captureRoute", json!(route))
}

fn check_vacancy(
    topology: &Value,
    owner: Option<&Value>,
    route: &str,
    models: Option<&Vec<Value>>,
) -> Result<(), Value> {
    for row in rows(topology) {
        if row.get("id") == owner || !claims_route(row, route) {
            continue;
        }
        match (models, row.get("models").and_then(Value::as_array)) {
            (None, None) => {
                return Err(fault(
                    CONFLICT,
                    format!("an embedding adapter for route \"{route}\" is already registered"),
                ));
            }
            (Some(models), Some(claims)) => {
                if let Some(model) = models
                    .iter()
                    .find(|model| claims.contains(model))
                    .and_then(Value::as_str)
                {
                    return Err(fault(
                        CONFLICT,
                        format!(
                            "an embedding adapter for route \"{route}\" and model \"{model}\" is already registered"
                        ),
                    ));
                }
            }
            _ => {}
        }
    }
    Ok(())
}

fn rows(value: &Value) -> impl DoubleEndedIterator<Item = &Value> {
    value.as_array().into_iter().flatten()
}

fn claims_route(row: &Value, name: &str) -> bool {
    row.get("routes")
        .and_then(Value::as_array)
        .is_some_and(|routes| routes.iter().any(|route| route == name))
}

fn replace(topology: Value, replacement: Value) -> Value {
    let mut rows = match topology {
        Value::Array(rows) => rows,
        _ => Vec::new(),
    };
    if let Some(row) = rows.iter_mut().find(|row| row.get("id") == replacement.get("id")) {
        *row = replacement;
    } else {
        rows.push(replacement);
    }
    Value::Array(rows)
}

pub(super) fn remove(input: &Value, host: &mut PolicyEffect<'_>) -> PolicyResult {
    let topology = host("topology", Value::Null)?;
    let next: Vec<_> = rows(&topology)
        .filter(|row| row.get("id") != Some(input))
        .cloned()
        .collect();
    if topology.as_array().is_some_and(|rows| rows.len() != next.len()) {
        host("commit", json!(next))?;
    }
    Ok(Value::Null)
}

pub(super) fn routes(topology: &Value) -> Value {
    let mut seen = HashSet::new();
    json!(
        rows(topology)
            .filter_map(|row| row.get("routes").and_then(Value::as_array))
            .flatten()
            .filter_map(Value::as_str)
            .filter(|name| seen.insert(*name))
            .collect::<Vec<_>>()
    )
}

pub(super) fn resolve(input: &Value) -> Value {
    let Some(topology) = input.get("topology") else {
        return Value::Null;
    };
    resolve_route(topology, input)
}

pub(super) fn resolve_route(topology: &Value, input: &Value) -> Value {
    let Some(route) = input.get("route").and_then(Value::as_str) else {
        return Value::Null;
    };
    let model = input.get("model");
    let mut wide = None;
    for row in rows(topology).rev().filter(|row| claims_route(row, route)) {
        match row.get("models").and_then(Value::as_array) {
            Some(models) if model.is_some_and(|model| models.contains(model)) => return row.clone(),
            None if wide.is_none() => wide = Some(row),
            _ => {}
        }
    }
    wide.cloned().unwrap_or_default()
}

pub(super) fn index(topology: &Value) -> Value {
    let mut index = TopologyIndex::default();
    for registration in rows(topology) {
        let id = registration.get("id").cloned().unwrap_or_default();
        let models = registration.get("models").and_then(Value::as_array);
        if let Some(routes) = registration.get("routes").and_then(Value::as_array) {
            for route in routes.iter().filter_map(Value::as_str) {
                index.add(&id, route, models.map(Vec::as_slice));
            }
        }
    }
    index.result()
}

#[derive(Default)]
struct TopologyIndex {
    routes: Vec<String>,
    models: Vec<String>,
    route_ids: std::collections::HashMap<String, usize>,
    model_ids: std::collections::HashMap<String, usize>,
    entries: Vec<Value>,
    words: Vec<Value>,
}

impl TopologyIndex {
    fn add(&mut self, id: &Value, route: &str, models: Option<&[Value]>) {
        let route_id = intern(&mut self.route_ids, &mut self.routes, route);
        self.entries.push(json!([id, route]));
        let slot = self.entries.len();
        let mut push = |model| {
            self.words
                .extend([json!(route_id), json!(model), id.clone(), json!(slot)])
        };
        if let Some(models) = models {
            for model in models.iter().filter_map(Value::as_str) {
                push(intern(&mut self.model_ids, &mut self.models, model));
            }
        } else {
            push(0);
        }
    }

    fn result(self) -> Value {
        json!({"routes": self.routes, "models": self.models, "entries": self.entries, "words": self.words})
    }
}

fn intern(ids: &mut std::collections::HashMap<String, usize>, names: &mut Vec<String>, name: &str) -> usize {
    *ids.entry(name.to_owned()).or_insert_with(|| {
        names.push(name.to_owned());
        names.len()
    })
}

pub(super) fn missing(host: &mut PolicyEffect<'_>) -> PolicyResult {
    let route = host("route", Value::Null)?;
    let model = host("model", Value::Null)?;
    let display = |value: &Value| value.get(0).and_then(Value::as_str).unwrap_or_default().to_owned();
    let message = format!(
        "no embedding adapter is registered for route \"{}\" and model \"{}\"",
        display(&route),
        display(&model),
    );
    let mut details = serde_json::Map::from_iter([
        ("code".into(), json!(crate::embedding::errors::ADAPTER_MISSING)),
        ("message".into(), json!(message)),
    ]);
    for (key, value) in [("provider", route), ("model", model)] {
        if value.get(1) == Some(&Value::Bool(true)) && !display(&value).is_empty() {
            details.insert(key.into(), json!(display(&value)));
        }
    }
    Err(Value::Object(details))
}
