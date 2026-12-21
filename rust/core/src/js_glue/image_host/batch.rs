//! Field selection is shared by request and persisted image traversal.
//! JS retains references, including duplicates. One mark per object crosses.
use super::{Images, Js, JsResult};

pub(super) fn install<J: Js>(js: J, api: &J::Value) -> JsResult<J, ()> {
    // Search untyped message containers as well as nested tool bodies.
    // Only typed blocks participate in the second, materializing traversal.
    let nested = [js.string("tool-result"), js.string("native-tool-call")];
    let selectors = js.record_static(&[
        ("tag", js.string("type")),
        ("leaf", js.string("image")),
        ("children", js.string("content")),
        (
            "containers",
            js.array(&[js.undefined(), nested[0].clone(), nested[1].clone()])?,
        ),
        ("blocks", js.array(&nested)?),
        ("envelope", js.string("message")),
        (
            "context",
            js.array(&[js.string("result"), js.string("additionalContext")])?,
        ),
    ])?;
    let render = js.function5(move |[api, policy, cache, image, _]| {
        Images { js, api, policy }.cached_placeholder(&cache, image)
    })?;
    js.call_static(api, "install", &[selectors, render])?;
    Ok(())
}

impl<J: Js> Images<J> {
    pub(super) fn total(&self, input: &J::Value) -> JsResult<J, f64> {
        let leaves = self.api("capture", std::slice::from_ref(input))?;
        let marks = self.js.copy_effect_bytes(&leaves)?;
        Ok(marks.iter().filter(|mark| **mark != 0).count() as f64)
    }
}
