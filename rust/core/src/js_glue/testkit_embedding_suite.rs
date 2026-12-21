use super::{
    Js, JsResult,
    callback::CallbackScope,
    promise::{Scope, promise},
};
use std::slice::from_ref;

pub(super) fn dispatch<J: Js>(js: J, args: J::Value, hooks: J::Value) -> JsResult<J> {
    let suite = js.equal(&js.get(&args, "0")?, &js.string("suite"));
    let fixture = js.get(&args, "1")?;
    let options = js.get(&args, "2")?;
    promise(js, |scope| async move {
        let timeouts = if suite {
            invoke(js, &hooks, "resolveTimeouts", &[options])?
        } else {
            options
        };
        let checks = collect(js, &scope, &hooks, (fixture, timeouts)).await?;
        if !suite {
            return Ok(checks);
        }
        let report = invoke(js, &hooks, "assembleReport", &[checks])?;
        if js.numeric(&js.get(&report, "failed")?).is_some_and(|count| count > 0.0) {
            let class = js.get(&hooks, "ProviderConformanceError")?;
            return Err(js.throw(js.construct(&class, &[report])?));
        }
        Ok(report)
    })
}

async fn collect<J: Js>(
    js: J,
    scope: &Scope<J>,
    hooks: &J::Value,
    (fixture, timeouts): (J::Value, J::Value),
) -> JsResult<J> {
    let collector = invoke(js, hooks, "createCheckCollector", &[])?;
    let context = js.record(&[
        ("fixture", fixture),
        ("timeouts", timeouts.clone()),
        ("check", js.get(&collector, "check")?),
        ("budget", js.get(&timeouts, "caseTimeoutMs")?),
    ])?;
    let checks = js.get(hooks, "checks")?;
    let mut callbacks = CallbackScope::new(js);
    let check = callbacks.function(move |[id, _, _]| {
        let id = js.text(&id).unwrap_or_default();
        js.call(&checks, &id, from_ref(&context))
    })?;
    let map = js.new_instance(
        "Map",
        &[js.array(&[js.array(&[js.string("testkit.embeddingCheck"), check])?])?],
    )?;
    scope
        .wait_result(invoke(
            js,
            hooks,
            "task",
            &[js.string("testkit.embedding"), js.null(), map],
        ))
        .await?;
    js.get(&collector, "checks")
}

fn invoke<J: Js>(js: J, hooks: &J::Value, name: &str, args: &[J::Value]) -> JsResult<J> {
    js.invoke(&js.get(hooks, name)?, &js.undefined(), args)
}
