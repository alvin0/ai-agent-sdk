//! The scheduler's Invoke action is the continuation packet. The host retains
//! the callback handles, while before::before selects the enter/finish pair
//! for this invocation (including replacement and review semantics).
use super::*;

pub(super) fn start<J: Js>(js: J, owner: &J::Value, effect: &J::Value) -> JsResult<J> {
    let callback = at(
        js,
        &js.get_object_static(owner, "policies")?,
        &js.get_object_static(effect, "policy")?,
    )?;
    let port = js.call_static(
        owner,
        "before",
        &[callback.clone(), js.get_object_static(owner, "cap")?, effect.clone()],
    )?;
    js.call_static(owner, "invoke", &[effect.clone(), callback, port])
}
