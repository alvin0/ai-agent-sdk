//! The JS host owns the live handles. A registration grant contains no callbacks.
use super::{Js, JsResult};
use crate::js_glue::{caller_store, engine_handles};
use crate::run_engine::host_plan::turn::Delivery;

pub(super) fn refusal<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let packet = js.text(&js.get_static(args, "1")?).unwrap_or_default();
    let Some(start) = crate::tool::grant::snapshot::turn::refusal(&packet) else {
        return Ok(js.undefined());
    };
    js.parse(js.string(&start.to_string()))
}

pub(super) fn attach<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let [engine, history] = js.read_slots(args, ["1", "2"])?;
    caller_store::session(js, &engine, &history, js.undefined())?;
    Ok(js.undefined())
}

pub(super) fn release<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    engine_handles::release(js, &js.get_static(args, "1")?)?;
    Ok(js.undefined())
}

pub(super) fn catalog<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let mask = crate::js_glue::descriptor_graph::word(js.numeric(&js.get_static(args, "1")?));
    let plan = Delivery::from(mask);
    let packet = serde_json::to_string(&plan).map_err(|_| js.error("Error", "Invalid turn grant"))?;
    Ok(js.string(&packet))
}
