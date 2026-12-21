use super::{
    Js, JsResult, Type, agent, iterable,
    leaf_effect::{decode, encode, freeze, json_number, observation},
    sync_policy,
};
use serde_json::{Value, json};

pub(super) fn dispatch<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let input = js.get(args, "1")?;
    match js.text(&js.get(args, "0")?).as_deref() {
        Some("options") => options(js, &input),
        Some("processors") => {
            components(
                js,
                "busProcessors",
                &fallback(js, &input, "processors", js.array(&[])?)?,
                "transform",
            )?;
            freeze(
                js,
                iterable::collect(js, &fallback(js, &input, "processors", js.array(&[])?)?)?,
            )
        }
        _ => registrations(js, input, &js.get(args, "2")?),
    }
}

fn fallback<J: Js>(js: J, input: &J::Value, key: &'static str, default: J::Value) -> JsResult<J> {
    let value = js.get_static(input, key)?;
    Ok(if js.nullish(&value) { default } else { value })
}

fn options<J: Js>(js: J, input: &J::Value) -> JsResult<J> {
    let options = observation(js, "busOptions", &Value::Null, |name, key| match name {
        "content" => encode(js, fallback(js, input, "content", js.string("none"))?),
        "minimumLogLevel" => encode(js, fallback(js, input, "minimumLogLevel", js.string("info"))?),
        "includeErrorStacks" => encode(js, fallback(js, input, "includeErrorStacks", js.boolean(false))?),
        "redactors" => {
            let values = fallback(js, input, "redactors", js.array(&[])?)?;
            components(js, "busRedactors", &values, "redact")?;
            Ok(Value::Null)
        }
        _ => {
            let value = sync_policy::at(js, input, key)?;
            Ok(json!([js.numeric(&value).map(json_number), js.nullish(&value)]))
        }
    })?;
    let output = decode(js, &options)?;
    let redactors = fallback(js, input, "redactors", js.array(&[])?)?;
    js.set_static(&output, "redactors", &freeze(js, iterable::collect(js, &redactors)?)?)?;
    js.copy_defined(&output, input, &["onHealthChange", "openSpan"])?;
    Ok(output)
}

fn components<J: Js>(js: J, operation: &str, values: &J::Value, method: &'static str) -> JsResult<J, ()> {
    let iterator = agent::sync_iterator(js, values)?;
    let mut component = js.undefined();
    observation(js, operation, &Value::Null, |name, _| match name {
        "next" => next(js, &iterator, &mut component),
        "id" => encode(js, js.get_static(&component, "id")?),
        _ => Ok(json!(js.type_of(&js.get_static(&component, method)?) == Type::Function)),
    })?;
    Ok(())
}

fn next<J: Js>(js: J, iterator: &J::Value, item: &mut J::Value) -> JsResult<J, Value> {
    let next = js.call_static(iterator, "next", &[])?;
    *item = js.get_static(&next, "value")?;
    Ok(json!(!js.truthy(&js.get_static(&next, "done")?)))
}

fn registrations<J: Js>(js: J, mode: J::Value, values: &J::Value) -> JsResult<J> {
    let mut cursor = agent::sync_iterator(js, values)?;
    let mut item = js.undefined();
    let mut supported = js.undefined();
    observation(js, "busRegistrations", &encode(js, mode)?, |name, _| match name {
        "next" => next(js, &cursor, &mut item),
        "restart" => {
            cursor = agent::sync_iterator(js, values)?;
            Ok(Value::Null)
        }
        "id" => encode(js, js.opt_get_static(&js.get_static(&item, "exporter")?, "id")?),
        "requirement" => encode(js, js.get_static(&item, "requirement")?),
        "boundary" => encode(js, js.get_static(&item, "boundary")?),
        "boundaryText" => encode(js, js.global_call("String", &[js.get_static(&item, "boundary")?])?),
        "captureSupported" => {
            supported = fallback(
                js,
                &js.get_static(&item, "exporter")?,
                "supportedBoundaries",
                js.array(&[js.string("none")])?,
            )?;
            Ok(Value::Null)
        }
        "hasExport" => Ok(json!(
            js.type_of(&js.get_static(&js.get_static(&item, "exporter")?, "export")?) == Type::Function
        )),
        _ => encode(
            js,
            js.call_static(&supported, "includes", &[js.get_static(&item, "boundary")?])?,
        ),
    })?;
    let capture = js.function(move |[item, _, _]| freeze(js, sync_policy::overlay(js, item)?))?;
    freeze(js, js.call_static(values, "map", &[capture])?)
}
