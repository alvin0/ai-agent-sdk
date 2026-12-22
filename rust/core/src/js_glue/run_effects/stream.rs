//! Stream errors are constructed only on failure. Read live constructors and
//! Object.assign in the same order as the host, after diagnostic extraction.
use super::{Js, JsResult};

pub(super) fn rejected<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let error = js.get_static(args, "1")?;
    if js.is_instance(&error, &js.get_static(args, "2")?)? {
        js.get_static(&error, "report")
    } else {
        Err(js.throw(error))
    }
}

pub(super) fn failure<J: Js>(js: J, args: &J::Value, operation: &str) -> JsResult<J> {
    let (message, code) = match operation {
        "abortStream" => ("Agent run was aborted", js.get_static(args, "1")?),
        "sealStream" => (
            "Runtime close sealed an unsettled agent run",
            js.string("RUNTIME_OPERATION_ABORTED"),
        ),
        "stopStream" => ("agent event consumer stopped", js.undefined()),
        _ => return Err(js.error("Error", "Unknown stream failure")),
    };
    let global = js.global()?;
    let error = js.construct(&js.get_static(&global, "Error")?, &[js.string(message)])?;
    if js.is_undefined(&code) {
        return Ok(error);
    }
    let object = js.get_static(&global, "Object")?;
    let assign = js.get_static(&object, "assign")?;
    js.invoke(&assign, &object, &[error, js.record_static(&[("code", code)])?])
}
