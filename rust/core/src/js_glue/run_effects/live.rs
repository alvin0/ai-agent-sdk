//! Materialize an S0b call without serializing live handles. Only the key
//! comes from the owner. Arguments include promises, exceptions and receivers.
use super::{Js, JsResult};
use crate::run_engine::host_executor::WireAction;

pub(in crate::js_glue) fn invoke<J: Js>(
    js: J,
    (decoder, ports): (&J::Value, &J::Value),
    key: &'static str,
    args: &[J::Value],
) -> JsResult<J> {
    let wire = WireAction::call(key, [0u8; 0]);
    let action =
        js.parse(js.string(&serde_json::to_string(&wire).map_err(|_| js.error("Error", "Invalid host action"))?))?;
    js.set_static(&action, "args", &js.array(args)?)?;
    js.invoke(decoder, &js.undefined(), &[action, ports.clone()])
}
