//! Only already-normalized embedding events may enter the local queue.
use super::{Js, JsResult};
use crate::js_glue::callback::member;
fn flat<J: Js>(j: J, caps: &J::Value, value: J::Value) -> JsResult<J, bool> {
    Ok(j.truthy(&j.call_static(caps, "flatRecord", &[value, j.string("reported")])?))
}
pub(in crate::js_glue) fn local_data<J: Js>(j: J, caps: &J::Value, event: &J::Value) -> JsResult<J, bool> {
    let data = || j.get_static(event, "data");
    let own = |key| -> JsResult<J, bool> {
        Ok(
            j.truthy(&member(j, &j.get_static(&j.global()?, "Object")?, "hasOwn")?(&[
                data()?,
                j.string(key),
            ])?),
        )
    };
    Ok(!own("error")?
        && flat(j, caps, j.get_static(event, "correlation")?)?
        && flat(j, caps, data()?)?
        && (!own("status")? || j.equal(&j.get_static(&data()?, "status")?, &j.string("success"))))
}
pub(super) fn capture<J: Js>(j: J, args: &J::Value) -> JsResult<J> {
    let [caps, local, port, event, supplied] = j.read_slots(args, ["2", "3", "4", "5", "6"])?;
    if j.truthy(&local)
        && j.nullish(&supplied)
        && j.truthy(&j.call_static(&caps, "inactive", std::slice::from_ref(&port))?)
        && !j.has(&j.get_static(&event, "resource")?, "attributes")?
        && flat(j, &caps, j.get_static(&event, "resource")?)?
        && local_data(j, &caps, &event)?
    {
        let receipts = j.invoke(
            &local,
            &j.undefined(),
            &[port.clone(), j.array(std::slice::from_ref(&event))?],
        )?;
        if !j.is_undefined(&receipts) {
            return Ok(j.undefined());
        }
    }
    // int32y observation-capability.ts:26
    j.call_labeled(&port, ("capture", "port.capture"), &[event])?;
    Ok(j.undefined())
}
