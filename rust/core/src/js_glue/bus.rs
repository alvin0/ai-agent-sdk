//! Read configuration before binding the live callbacks to the queue.
use super::{Js, JsResult};

pub(super) fn open<J: Js>(js: J, input: J::Value, hooks: J::Value) -> JsResult<J> {
    let scope = js.call(&hooks, "createObservationRunScope", &[])?;
    let correlation = health_correlation(js, &hooks, &scope)?;
    let mode = js.get(&input, "mode")?;
    let mode = if js.nullish(&mode) {
        js.string("operational")
    } else {
        mode
    };
    let mode = js.call(&hooks, "observationPolicy", &[js.string("busMode"), mode])?;
    let resource = js.call(&hooks, "busResource", std::slice::from_ref(&input))?;
    let exporters = js.get(&input, "exporters")?;
    let exporters = if js.nullish(&exporters) {
        js.array(&[])?
    } else {
        exporters
    };
    let registrations = js.call(&hooks, "validateRegistrations", &[mode.clone(), exporters])?;
    let processors = js.call(&hooks, "busProcessors", std::slice::from_ref(&input))?;
    let options = js.call(&hooks, "busOptions", &[input])?;
    let config = js.record_static(&[
        ("mode", mode),
        ("resource", resource),
        ("registrations", registrations),
        ("processors", processors),
        ("options", options),
        ("scope", scope),
        ("correlation", correlation),
    ])?;
    js.call_static(&hooks, "bindBus", &[config, hooks.clone()])
}

fn health_correlation<J: Js>(js: J, hooks: &J::Value, scope: &J::Value) -> JsResult<J> {
    let id = js.call(hooks, "createOperationId", &[])?;
    let span = js.call(
        hooks,
        "createCoreSpan",
        &[js.record(&[
            ("name", js.string("sdk.integration.request")),
            ("runId", id),
            ("startedAt", js.call(hooks, "observationTimestamp", &[])?),
            ("monotonicMs", js.call(scope, "monotonicMs", &[])?),
        ])?],
    )?;
    js.get(&span, "correlation")
}
