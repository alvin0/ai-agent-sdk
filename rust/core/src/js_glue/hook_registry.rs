use super::{Js, JsResult, callback::callback_with, sync_policy};
use serde_json::Value;

pub(super) fn dispatch<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let method = js.text(&js.get(args, "0")?).unwrap_or_default();
    let value = js.get(args, "1")?;
    match method.as_str() {
        "registrations" => registrations(js, &value, js.get(args, "2")?),
        "matches" => matches(js, &value, [js.get(args, "2")?, js.get(args, "3")?, js.get(args, "4")?]),
        "scope" => scope(js, args, value),
        "assertRunning" => crate::run_engine::hook_port::check_running(
            !js.is_undefined(&js.get_static(&value, "stopReason")?),
            || {
                let reason = js.get_static(&value, "stopReason")?;
                Err(js.throw(js.construct(&js.get(args, "3")?, &[reason])?))
            },
            || {
                js.call_static(&js.get(args, "2")?, "throwIfAborted", &[])?;
                Ok(js.undefined())
            },
        ),
        _ => Err(js.error("TypeError", "Unknown lifecycle registry operation")),
    }
}

fn registrations<J: Js>(js: J, sources: &J::Value, event: J::Value) -> JsResult<J> {
    let project = js.function(move |[source, _, _]| {
        let value = property(js, &source, event.clone())?;
        if js.nullish(&value) { js.array(&[]) } else { Ok(value) }
    })?;
    js.call_static(sources, "flatMap", &[project])
}

fn matches<J: Js>(js: J, registry: &J::Value, [event, tool, hook]: [J::Value; 3]) -> JsResult<J> {
    let registrations = js.call_static(registry, "registrations", std::slice::from_ref(&event))?;
    let result = sync_policy::agent(js, "hookMatchesTool", &Value::Null, |effect, input| {
        if effect == "count" {
            return sync_policy::encode(js, js.get_static(&registrations, "length")?);
        }
        let item = sync_policy::at(js, &registrations, input)?;
        let background = js.truthy(&js.get_static(&item, "async")?);
        crate::team::host_receipts::foreground_match(background, || {
            let result = js.invoke(
                &hook,
                &js.undefined(),
                &[
                    event.clone(),
                    js.record(&[("toolName", tool.clone())])?,
                    js.get_static(&item, "matcher")?,
                ],
            )?;
            Ok(js.truthy(&result))
        })
        .map(Value::Bool)
    })?;
    Ok(js.boolean(result == true))
}

fn scope<J: Js>(js: J, args: &J::Value, registry: J::Value) -> JsResult<J> {
    let resolve = callback_with(js, &registry, |js, registry, args| {
        js.call_static(&registry, "registrations", args)
    })?;
    js.invoke(
        &js.get(args, "5")?,
        &js.undefined(),
        &[resolve, js.get(args, "2")?, js.get(args, "3")?, js.get(args, "4")?],
    )
}

fn property<J: Js>(js: J, source: &J::Value, key: J::Value) -> JsResult<J> {
    js.call_static(&js.global_value("Reflect")?, "get", &[source.clone(), key])
}
