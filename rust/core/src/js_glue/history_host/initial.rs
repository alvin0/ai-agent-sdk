//! Initial rows already belong to a session journal. Only materialize the
//! full history when a richer operation or reentrant callback requires it.
use super::{Js, JsResult};

pub(super) fn materialize<J: Js>(js: J, api: &J::Value, state: J::Value) -> JsResult<J> {
    let [owner, transfer, limits, rows, bytes] =
        js.read_slots(&state, ["owner", "transfer", "limits", "rows", "bytes"])?;
    let object = js.global_value("Object")?;
    let hooks = js.call_static(&object, "create", std::slice::from_ref(api))?;
    js.define(&hooks, "transfer", &transfer)?;
    let host = super::create(js, hooks, owner.clone(), limits)?;
    if js.truthy(&js.get_static(&rows, "length")?) {
        let validation = super::validate(js, api, &rows)?;
        let payload = js.record_static(&[("entries", rows), ("bytes", bytes), ("validation", validation)])?;
        js.call_static(&host, "hydrate", &[payload])?;
    }
    let record = js.call_static(&js.get_static(api, "histories")?, "get", &[owner])?;
    let prior = take(js, &record)?;
    if !js.nullish(&prior) {
        js.opt_call(&js.get_static(&prior, "journal")?, "free", &[])?;
    }
    Ok(host)
}

/// Hand an unmaterialized journal to its next owner exactly once.
pub(super) fn take<J: Js>(js: J, record: &J::Value) -> JsResult<J> {
    let initial = js.get_static(record, "initial")?;
    js.set_static(record, "initial", &js.undefined())?;
    Ok(initial)
}
