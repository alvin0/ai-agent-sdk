use super::{Js, JsResult, live, receipts};
use crate::js_glue::callback::bind_callback;

fn answer<J: Js>(js: J, state: &J::Value, kind: &str, value: J::Value) -> JsResult<J> {
    let get = |k| js.get_static(state, k);
    receipts::answer(
        js,
        &js.array(&[
            js.undefined(),
            get("id")?,
            get("parent")?,
            get("signal")?,
            js.string(kind),
            value,
            get("messageOf")?,
        ])?,
    )
}

pub(super) fn run<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let at = |k| js.get_static(args, k);
    let request = at("2")?;
    let parent = at("4")?;
    let decoder = at("5")?;
    let ports = at("6")?;
    let state = js.record_static(&[
        ("id", js.get_static(&request, "requestId")?),
        ("parent", parent.clone()),
        ("signal", parent.clone()),
        ("messageOf", js.get_static(&ports, "messageOf")?),
    ])?;
    if js.truthy(&js.get_static(&parent, "aborted")?) {
        return answer(js, &state, "abort", js.undefined());
    }
    let timeout = js.new_instance(
        "DOMException",
        &[
            js.string("The operation was aborted due to timeout"),
            js.string("TimeoutError"),
        ],
    )?;
    let scope = live::invoke(js, (&decoder, &ports), "timedScope", &[parent, at("3")?, timeout])?;
    let signal = js.get_static(&scope, "signal")?;
    js.set_static(&state, "signal", &signal)?;
    let settle =
        |kind: &'static str| bind_callback(js, &state, move |[state, value, _]| answer(js, &state, kind, value));
    let dispatch = (|| {
        let abort = js.call_static(&scope, "cancellation", &[settle("abort")?])?;
        let task = live::invoke(js, (&decoder, &at("1")?), "request", &[request, signal])?;
        let pending = js.call_static(&task, "then", &[settle("value")?, settle("reject")?])?;
        js.call_static(&js.global_value("Promise")?, "race", &[js.array(&[abort, pending])?])
    })();
    match dispatch {
        Ok(pending) => {
            let settled = js.call_static(&pending, "catch", &[settle("throw")?])?;
            js.call_static(&settled, "finally", &[js.get_static(&scope, "close")?])
        }
        Err(e) => {
            let result = answer(js, &state, "throw", js.caught(e)?);
            js.call_static(&scope, "close", &[])?;
            result
        }
    }
}
