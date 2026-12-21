use super::{Js, JsResult, callback, iterable};
use crate::protocol::blocks::{BlockProjection, kind_code, project_stream_blocks};

pub(super) fn project<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let values = js.get_static(args, "0")?;
    let inspect = js.get_static(args, "1")?;
    let mode = js.get_static(args, "2")?;
    let kinds = js.new_instance("Uint8Array", &[js.get_static(&values, "length")?])?;
    let mut index = 0_usize;
    iterable::for_each(js, &values, |value| {
        let kind = callback::call_sync(js, "projectBlockKind", || {
            js.invoke(&inspect, &js.undefined(), &[value])
        })?;
        let code = js.text(&kind).map_or(0, |kind| kind_code(&kind));
        js.set(&kinds, &index.to_string(), &js.number(f64::from(code)))?;
        index += 1;
        Ok(())
    })?;
    let mode = BlockProjection::try_from(js.numeric(&mode).unwrap_or(f64::NAN))
        .map_err(|error| js.error("Error", &error.to_string()))?;
    let selected = project_stream_blocks(&js.copy_bytes(&kinds)?, mode);
    let values: Vec<_> = selected.into_iter().map(|flag| js.number(f64::from(flag))).collect();
    js.new_instance("Uint8Array", &[js.array(&values)?])
}
