// The two predicates run on host arrays. Array.some, including its early
// exit, sparse slots and custom receivers, is part of the read contract.
// No handle table or serialized copy of a message is needed for a boolean.
use super::{Js, JsResult, bind_shared};

pub(super) fn probe<J: Js>(js: J, image: bool) -> JsResult<J> {
    let target = js.string(if image { "image" } else { "document" });
    let block = bind_shared(js, "probeBlock", &target, |js, [target, block, _]| {
        matches_block(js, &target, &block)
    })?;
    bind_shared(js, "probeMessage", &block, |js, [block, message, _]| {
        js.call_static(&js.get_static(&message, "content")?, "some", &[block])
    })
}

fn matches_block<J: Js>(js: J, target: &J::Value, block: &J::Value) -> JsResult<J> {
    let is = |kind: &J::Value| -> JsResult<J, bool> { Ok(js.equal(&js.get_static(block, "type")?, kind)) };
    if is(target)? {
        return Ok(js.boolean(true));
    }
    if !is(&js.string("tool-result"))? && !is(&js.string("native-tool-call"))? {
        return Ok(js.boolean(false));
    }
    let nested = js.get_static(block, "content")?;
    let target = target.clone();
    let test = js.function(move |[child, _, _]| matches_block(js, &target, &child))?;
    js.call_static(&nested, "some", &[test])
}
