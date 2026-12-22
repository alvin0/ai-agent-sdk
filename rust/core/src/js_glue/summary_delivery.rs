//! Keep the cursor, awaits and iterator disposal in the host. Rust chooses
//! the report boundary and completes each model receipt exactly once.
use super::{Js, JsResult, callback::bind_methods};

pub(super) fn open<J: Js>(js: J, api: J::Value) -> JsResult<J> {
    let state = js.record_static(&[("finished", js.boolean(false)), ("batch", js.undefined())])?;
    let port = bind_methods(
        js,
        (&api, &state),
        &["pull", "resume", "cleanup"],
        move |api, state, method, [value, _]| {
            let get = |key| js.get_object_static(&api, key);
            let route = get("route")?;
            match method {
                "pull" => {
                    if !js.truthy(&value) {
                        let diagnostic = js.call_static(&api, "missing", &[])?;
                        return Err(js.throw(js.new_instance("Error", &[diagnostic])?));
                    }
                    js.set_static(&state, "batch", &value)?;
                    if js.truthy(&js.get_static(&route, "collect")?) && js.truthy(&js.get_static(&value, "eof")?) {
                        return report(js, &api, "collectReport", "report");
                    }
                    complete(js, &state, &api)
                }
                "resume" => complete(js, &state, &api),
                _ => {
                    if !js.truthy(&js.get_static(&route, "collectCleanup")?) {
                        return Ok(js.undefined());
                    }
                    if js.truthy(&value) {
                        report(js, &api, "collectReport", "report")
                    } else {
                        report(js, &api, "unsettled", "unsettled")
                    }
                }
            }
        },
    )?;
    js.set_static(&port, "state", &state)?;
    Ok(port)
}

fn complete<J: Js>(js: J, state: &J::Value, api: &J::Value) -> JsResult<J> {
    let batch = js.get_object_static(state, "batch")?;
    js.set_static(state, "batch", &js.undefined())?;
    let error = js.get_static(&batch, "error")?;
    if !js.is_undefined(&error) {
        return Err(js.throw(js.get_static(&error, "reason")?));
    }
    let eof = js.get_static(&batch, "eof")?;
    js.set_static(state, "finished", &eof)?;
    let reply = js.record_static(&[
        ("kind", js.string("model")),
        ("id", js.number(0.)),
        ("chunks", js.get_static(&batch, "chunks")?),
        ("eof", eof.clone()),
    ])?;
    let sequence = if js.truthy(&eof) {
        js.call_static(api, "finish", &[])?
    } else {
        js.undefined()
    };
    js.call_static(api, "commit", &[js.array(&[reply])?, sequence])
}

fn report<J: Js>(js: J, api: &J::Value, op: &str, method: &'static str) -> JsResult<J> {
    js.record_static(&[("op", js.string(op)), ("value", js.call_static(api, method, &[])?)])
}
