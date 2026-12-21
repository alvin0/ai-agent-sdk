use super::{Js, JsResult};
use crate::interop::{conflicting_write_scopes, normalize_write_scope};
use crate::js_glue::callback::bind_callback;

pub(super) fn dispatch<J: Js>(js: J, args: J::Value, hooks: J::Value) -> JsResult<J> {
    let command = js.text(&js.get(&args, "0")?).unwrap_or_default();
    let first = js.get(&args, "1")?;
    match command.as_str() {
        "normalize" => {
            let valid = js.call(&hooks, "nonEmpty", &[first, js.string("worker write scope")])?;
            let trimmed = js.call(&valid, "trim", &[])?;
            let units = units(js, trimmed)?;
            let normalized =
                normalize_write_scope(&units).map_err(|error| js.error("TypeError", &error.to_string()))?;
            from_units(js, &normalized)
        }
        "overlap" => {
            let left = pack(js, &js.array(&[first])?)?;
            let right = pack(js, &js.array(&[js.get(&args, "2")?])?)?;
            Ok(js.boolean(!conflicts(js, &left, &right)?.is_empty()))
        }
        "prepare" => prepare(js, first),
        _ => Err(js.error("TypeError", "Unknown team write scope command")),
    }
}

pub(super) fn prepare<J: Js>(js: J, writes: J::Value) -> JsResult<J> {
    let packed = pack(js, &writes)?;
    let all = packed.clone();
    let all = bind_callback(js, &writes, move |[writes, other, _]| {
        let other = pack(js, &other)?;
        let rows = conflicts(js, &all, &other)?
            .into_iter()
            .map(|index| js.get(&writes, &index.to_string()))
            .collect::<JsResult<J, Vec<_>>>()?;
        js.array(&rows)
    })?;
    let any =
        js.function(move |[other, _, _]| Ok(js.boolean(!conflicts(js, &packed, &pack(js, &other)?)?.is_empty())))?;
    js.record(&[("all", all), ("any", any)])
}

fn pack<J: Js>(js: J, writes: &J::Value) -> JsResult<J, Vec<u32>> {
    let mut packed = Vec::new();
    for write in js.elements(writes)? {
        let path = units(js, write)?;
        let length = u32::try_from(path.len()).map_err(|_| js.error("RangeError", "Invalid write scope length"))?;
        packed.push(length);
        packed.extend(path.into_iter().map(u32::from));
    }
    Ok(packed)
}

fn units<J: Js>(js: J, value: J::Value) -> JsResult<J, Vec<u16>> {
    let text = super::managed_scheduling::encode(js, value)?;
    Ok(crate::js_json_utf16::units(text.as_str().unwrap_or_default()))
}

fn from_units<J: Js>(js: J, units: &[u16]) -> JsResult<J> {
    let mut text = js.string("");
    let constructor = js.global_value("String")?;
    for chunk in units.chunks(4096) {
        let codes = chunk.iter().map(|code| js.number(f64::from(*code))).collect::<Vec<_>>();
        let part = js.call(&constructor, "fromCharCode", &codes)?;
        text = js.call(&text, "concat", &[part])?;
    }
    Ok(text)
}

fn conflicts<J: Js>(js: J, left: &[u32], right: &[u32]) -> JsResult<J, Vec<u32>> {
    conflicting_write_scopes(left, right).map_err(|error| js.error("TypeError", &error.to_string()))
}
