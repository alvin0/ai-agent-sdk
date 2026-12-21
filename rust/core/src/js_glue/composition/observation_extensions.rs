use super::{from_host, policy, scalar, to_host};
use crate::js_glue::{Js, JsResult, Type, session::freeze};
use serde_json::{Value, json};

pub(in crate::js_glue) fn dispatch<J: Js>(js: J, name: &str, args: &J::Value) -> JsResult<J> {
    match name {
        "compositionObservationExtensions" => extensions(js, args),
        _ => completeness(js, args),
    }
}

fn extensions<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let kind = js.text(&js.get(args, "0")?).unwrap_or_default();
    let value = js.get(args, "1")?;
    if kind == "span" {
        if js.is_undefined(&value) {
            return Ok(value);
        }
        if js.type_of(&value) != Type::Function {
            return Err(js.error("TypeError", "Invalid observation span backend"));
        }
        let context = js.record(&[("receiver", js.get(args, "2")?), ("backend", value)])?;
        return crate::js_glue::callback::bind_callback(js, &context, move |[context, input, _]| {
            js.call(
                &js.global_value("Reflect")?,
                "apply",
                &[
                    js.get(&context, "backend")?,
                    js.get(&context, "receiver")?,
                    js.array(&[input])?,
                ],
            )
        });
    }
    let hooks = js.get(args, "2")?;
    let mut raw = js.undefined();
    let mut sources = Vec::new();
    let ids = policy(js, "observationExtensionIds", &json!(kind), |operation, input| {
        if operation == "entries" {
            raw = if js.is_undefined(&value) {
                js.array(&[])?
            } else {
                hook(js, &hooks, "arrayData", &[value.clone(), to_host(js, &input)?])?
            };
            return from_host(js, js.get(&raw, "length")?);
        }
        let source = hook(js, &hooks, "objectValue", &[js.get(&raw, &input.to_string())?])?;
        let id = hook(js, &hooks, "ownData", &[source.clone(), js.string("id")])?;
        sources.push(source);
        scalar(js, id)
    })?;
    let method = if kind == "processor" { "transform" } else { "redact" };
    let entries = sources
        .into_iter()
        .zip(ids.as_array().into_iter().flatten())
        .map(|(source, id)| {
            let method_value = hook(js, &hooks, "capturedMethod", &[source, js.string(method)])?;
            freeze(js, js.record(&[("id", to_host(js, id)?), (method, method_value)])?)
        })
        .collect::<JsResult<J, Vec<_>>>();
    match entries {
        Ok(entries) => freeze(js, js.array(&entries)?),
        Err(error) => {
            js.caught(error)?;
            Err(js.error("TypeError", &format!("Invalid observation {kind} method")))
        }
    }
}

fn completeness<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let input = js.get(args, "0")?;
    let evidence = js.get(args, "1")?;
    let result = policy(js, "integrationCompleteness", &Value::Null, |effect, _| {
        let value = match effect {
            "hasExpected" => return Ok(json!(!js.is_undefined(&js.get(&input, "expected")?))),
            "health" => js.record(&[
                (
                    "integrationEvidence",
                    js.get(&js.get(&input, "health")?, "integrationEvidence")?,
                ),
                ("source", js.get(&input, "source")?),
                ("diagnosticEvictions", js.get(&input, "diagnosticEvictions")?),
                ("cleanup", js.get(&input, "cleanup")?),
            ])?,
            "accepted" => js.get(&input, "acceptedEventIds")?,
            "expected" => js.get(&input, "expected")?,
            "events" => integration_events(js, &js.get(&input, "events")?, &evidence)?,
            _ => js.null(),
        };
        from_host(js, value)
    })?;
    freeze(js, to_host(js, &result)?)
}

fn integration_events<J: Js>(js: J, events: &J::Value, evidence: &J::Value) -> JsResult<J> {
    let accepted = js.call(events, "filter", std::slice::from_ref(evidence))?;
    let rows = js
        .elements(&accepted)?
        .iter()
        .map(|event| {
            let fields = js.get(&js.get(event, "data")?, "fields")?;
            js.record(&[
                ("eventId", js.get(event, "eventId")?),
                (
                    "family",
                    js.global_call("String", &[js.get(&fields, "integrationFamily")?])?,
                ),
                (
                    "operation",
                    js.global_call("String", &[js.get(&fields, "integrationOperation")?])?,
                ),
                ("kind", js.get(&fields, "kind")?),
                ("operationId", js.get(&fields, "operationId")?),
                ("attemptId", js.get(&fields, "attemptId")?),
            ])
        })
        .collect::<JsResult<J, Vec<_>>>()?;
    js.array(&rows)
}

fn hook<J: Js>(js: J, hooks: &J::Value, name: &str, args: &[J::Value]) -> JsResult<J> {
    js.invoke(&js.get(hooks, name)?, &js.undefined(), args)
}
