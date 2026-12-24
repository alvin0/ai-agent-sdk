use super::{capture_effects_with, from_host, policy, scalar, session_config::hook, to_host};
use crate::js_glue::{Js, JsResult, session::freeze};
use serde_json::{Value, json};

pub(super) struct Preflight<J: Js> {
    pub js: J,
    pub hooks: J::Value,
    pub signal: J::Value,
}

impl<J: Js> Preflight<J> {
    pub fn hook(&self, key: &str, args: &[J::Value]) -> JsResult<J> {
        hook(self.js, &self.hooks, key, args)
    }

    pub fn check(&self) -> JsResult<J, ()> {
        self.hook("checkPreflightAbort", std::slice::from_ref(&self.signal))?;
        Ok(())
    }

    pub fn invalid(&self) -> J::Error {
        match self.check().and_then(|()| self.hook("invalidPreflight", &[])) {
            Ok(error) => self.js.throw(error),
            Err(error) => error,
        }
    }

    pub fn run(
        &self,
        name: &str,
        input: &Value,
        effect: impl FnMut(&str, Value) -> JsResult<J, Value>,
    ) -> JsResult<J, Value> {
        capture_effects_with::<J>(
            |host| crate::composition::dispatch(name, input, host),
            effect,
            |fault| {
                let js = self.js;
                match self.check().and_then(|()| {
                    js.construct(
                        &js.get(&self.hooks, "AgentRuntimeConstructionError")?,
                        &[to_host(js, fault)?],
                    )
                }) {
                    Ok(error) => js.throw(error),
                    Err(error) => error,
                }
            },
        )
    }

    pub fn object(&self, value: J::Value) -> JsResult<J> {
        self.hook("objectValue", &[value])
    }

    pub fn field(&self, source: &J::Value, key: &str, required: bool) -> JsResult<J> {
        let js = self.js;
        self.hook("ownData", &[source.clone(), js.string(key), js.boolean(required)])
    }

    pub fn array(&self, value: J::Value, limit: &Value) -> JsResult<J> {
        self.hook("arrayData", &[value, to_host(self.js, limit)?])
    }

    pub fn at(&self, items: &J::Value, index: &Value) -> JsResult<J> {
        self.js.get(items, &index.to_string())
    }

    pub fn map(&self, name: &str) -> JsResult<J> {
        let js = self.js;
        let value = js.get(&self.hooks, name)?;
        if !js.is_undefined(&value) {
            return Ok(value);
        }
        let map = js.new_instance("WeakMap", &[])?;
        js.set(&self.hooks, name, &map)?;
        Ok(map)
    }

    pub fn capture(&self, plan: J::Value, capture: impl FnOnce(J::Value) -> JsResult<J>) -> JsResult<J> {
        self.check()?;
        let js = self.js;
        let methods = self.map("methods")?;
        let previous = js.call(&methods, "get", std::slice::from_ref(&plan))?;
        if !js.is_undefined(&previous) {
            return Ok(previous);
        }
        let sources = self.map("sources")?;
        let input = js.call(&sources, "get", std::slice::from_ref(&plan))?;
        if js.is_undefined(&input) {
            return Err(self.invalid());
        }
        js.call(&sources, "delete", std::slice::from_ref(&plan))?;
        let result = capture(input).map_err(|_| self.invalid())?;
        js.call(&methods, "set", &[plan, result.clone()])?;
        Ok(result)
    }

    pub fn remember(&self, plan: J::Value, sources: J::Value) -> JsResult<J> {
        self.js.call(&self.map("sources")?, "set", &[plan.clone(), sources])?;
        Ok(plan)
    }
}

fn text(value: &Value, index: usize) -> &str {
    value.get(index).and_then(Value::as_str).unwrap_or_default()
}

pub(super) fn exporters<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let operation = js.get(args, "0")?;
    let input = js.get(args, "1")?;
    let host = Preflight {
        js,
        hooks: js.get(args, "2")?,
        signal: js.get(args, "3")?,
    };
    match js.text(&operation).as_deref() {
        Some("metadata") => exporter_metadata(&host, &input),
        Some("exporter") => exporter_view(&host, input, js.get(args, "4")?),
        // Every failure to read a definition is the same construction error.
        Some("define") => host
            .object(input)
            .and_then(|source| {
                let metadata = exporter_metadata(&host, &source)?;
                exporter_view(&host, source, metadata)
            })
            .map_err(|_| host.invalid()),
        Some("identities") => exporter_identities(&host, input),
        Some("methods") => host.capture(input.clone(), |sources| {
            let registrations = js.get(&input, "registrations")?;
            let metadata = js.call(
                &registrations,
                "map",
                &[js.function(move |[row, _, _]| js.get(&row, "exporter"))?],
            )?;
            let views = capture_exporters(&host, &sources, &metadata)?;
            let mut result = Vec::new();
            for (row, exporter) in js.elements(&registrations)?.into_iter().zip(js.elements(&views)?) {
                let record = super::super::sync_policy::overlay(js, row)?;
                js.set(&record, "exporter", &exporter)?;
                result.push(freeze(js, record)?);
            }
            freeze(js, js.array(&result)?)
        }),
        _ => Err(js.error("TypeError", "Unknown exporter preflight operation")),
    }
}

fn exporter_metadata<J: Js>(host: &Preflight<J>, source: &J::Value) -> JsResult<J> {
    let js = host.js;
    let value = policy(js, "exporterMetadata", &json!(0), |_, payload| {
        exporter_field(host, source, text(&payload, 1))
    })?;
    freeze_metadata(js, to_host(js, &value)?)
}

fn exporter_view<J: Js>(host: &Preflight<J>, source: J::Value, metadata: J::Value) -> JsResult<J> {
    let js = host.js;
    let views = capture_exporters(host, &js.array(&[source])?, &js.array(&[metadata])?)?;
    js.get(&views, "0")
}

fn exporter_field<J: Js>(host: &Preflight<J>, source: &J::Value, field: &str) -> JsResult<J, Value> {
    let js = host.js;
    let value = host.field(source, field, !matches!(field, "kind" | "apiVersion"))?;
    if field != "supportedBoundaries" {
        return scalar(js, value);
    }
    let values = host.array(value, &json!(3))?;
    js.elements(&values)?
        .into_iter()
        .map(|value| scalar(js, value))
        .collect()
}

fn freeze_metadata<J: Js>(js: J, metadata: J::Value) -> JsResult<J> {
    freeze(js, js.get(&metadata, "supportedBoundaries")?)?;
    freeze(js, metadata)
}

fn exporter_identities<J: Js>(host: &Preflight<J>, input: J::Value) -> JsResult<J> {
    host.check()?;
    let js = host.js;
    let mut rows = js.undefined();
    let sources = js.array(&[])?;
    let result = host.run("exporterIdentities", &Value::Null, |kind, payload| {
        let mut effect = || match kind {
            "checkAbort" => host.check().map(|()| Value::Null),
            "registrations" => {
                rows = host.array(input.clone(), &payload)?;
                from_host(js, js.get(&rows, "length")?)
            }
            "source" => {
                let source = host.object(host.at(&rows, &payload)?)?;
                let exporter = host.object(host.field(&source, "exporter", true)?)?;
                js.set(&sources, &payload.to_string(), &exporter)?;
                Ok(Value::Null)
            }
            "exporterField" => exporter_field(
                host,
                &host.at(&sources, payload.get(0).unwrap_or(&Value::Null))?,
                text(&payload, 1),
            ),
            "registrationField" => {
                let row = host.object(host.at(&rows, payload.get(0).unwrap_or(&Value::Null))?)?;
                scalar(js, host.field(&row, text(&payload, 1), true)?)
            }
            _ => Ok(Value::Null),
        };
        effect().map_err(|_| host.invalid())
    })?;
    let registrations = to_host(js, &result)?;
    for row in js.elements(&registrations)? {
        freeze_metadata(js, js.get(&row, "exporter")?)?;
        freeze(js, row)?;
    }
    let plan = freeze(js, js.record(&[("registrations", freeze(js, registrations)?)])?)?;
    host.remember(plan, freeze(js, sources)?)
}

fn capture_exporters<J: Js>(host: &Preflight<J>, sources: &J::Value, metadata: &J::Value) -> JsResult<J> {
    let js = host.js;
    let mut methods = Vec::new();
    for _ in js.elements(sources)? {
        methods.push(js.object()?);
    }
    let count = from_host(js, js.get(sources, "length")?)?;
    policy(js, "exporterMethods", &count, |kind, payload| {
        if kind == "checkAbort" {
            return host.check().map(|()| Value::Null);
        }
        let index = payload.get(0).unwrap_or(&Value::Null);
        let key = text(&payload, 1);
        let required = payload.get(2).and_then(Value::as_bool).unwrap_or_default();
        let name = if required {
            "capturedMethod"
        } else {
            "capturedOptionalMethod"
        };
        let method = host.hook(name, &[host.at(sources, index)?, js.string(key)])?;
        if !js.is_undefined(&method)
            && let Some(target) = index
                .as_u64()
                .and_then(|i| usize::try_from(i).ok())
                .and_then(|i| methods.get(i))
        {
            js.set(target, key, &method)?;
        }
        Ok(Value::Null)
    })?;
    let mut views = Vec::new();
    for (value, methods) in js.elements(metadata)?.into_iter().zip(methods) {
        let row = js.record(&[
            ("kind", js.string("observation-exporter")),
            ("apiVersion", js.get(&host.hooks, "OBSERVATION_EXPORTER_API_VERSION")?),
        ])?;
        js.spread(&row, value)?;
        js.spread(&row, methods)?;
        views.push(freeze(js, row)?);
    }
    js.array(&views)
}
