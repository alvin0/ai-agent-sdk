//! Cached primitive grants. Only facts that affect a decision participate in the mask.
use super::{Js, JsResult};
use crate::run_engine::host_plan::wave::{SlotGrant, Wave};

fn encode(flags: &[bool]) -> f64 {
    flags
        .iter()
        .rev()
        .fold(0.0, |v, bit| v * 2.0 + f64::from(u8::from(*bit)))
}

pub(super) fn plan<J: Js>(js: J, value: &J::Value, slots: bool) -> JsResult<J> {
    let bits = crate::js_glue::descriptor_graph::word(js.numeric(value));
    let result = if slots {
        let s = SlotGrant::from(bits);
        encode(&[
            s.wait, s.probe, s.defer, s.deadline, s.ending, s.cancel, s.drain, s.close,
        ])
    } else {
        let w = Wave::from(bits);
        encode(&[w.listen, w.hold, w.commit, w.cleanup, w.linger, w.late, w.timed])
    };
    Ok(js.number(result))
}
