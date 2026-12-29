//! Cached primitive grants. Only facts that affect a decision participate in the mask.
use super::{Js, JsResult};
use crate::run_engine::host_plan::wave::{SlotGrant, Wave};

pub(super) fn plan<J: Js>(js: J, value: &J::Value, slots: bool) -> JsResult<J> {
    let bits = crate::js_glue::descriptor_graph::word(js.numeric(value));
    let result = if slots {
        SlotGrant::from(bits).bits()
    } else {
        Wave::from(bits).bits()
    };
    Ok(js.number(f64::from(result)))
}
