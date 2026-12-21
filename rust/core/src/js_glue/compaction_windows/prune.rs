use super::{Js, JsResult, Type, Window, number, slice, windows};
use crate::{
    js_glue::{iterable, sync_policy},
    memory::plan_compaction_prune,
};
use std::cell::Cell;

const MARKER: &str = "\n…[tool result pruned for context]…\n";

pub(in crate::js_glue) fn plan<J: Js>(js: J, blocks: &J::Value, max: &J::Value) -> JsResult<J> {
    let max = number(js, max);
    let mut units = 0.0;
    let mut texts = Vec::new();
    iterable::for_each(js, blocks, |block| {
        let text = js.get_static(&block, "text")?;
        if js.type_of(&text) == Type::String {
            units += js.string_units(&text).unwrap_or_default();
        }
        texts.push(text);
        Ok(())
    })?;
    if texts.iter().any(|text| js.type_of(text) != Type::String) {
        return Ok(js.undefined());
    }
    if units <= max {
        return Ok(js.null());
    }
    let lengths = texts
        .iter()
        .map(|text| {
            let count = points(js, text)?.count();
            u32::try_from(count).map_err(|_| js.error("RangeError", "Tool result text is too large"))
        })
        .collect::<JsResult<J, Vec<_>>>()?;
    let plan = plan_compaction_prune(max, &lengths).map_err(|error| js.error("Error", &error.to_string()))?;
    let [before, after, rest @ ..] = plan.as_slice() else {
        return Ok(js.null());
    };
    let windows = windows(rest);
    let cursor = Cell::new(0);
    let cut = js.function(move |[text, _, _]| {
        let index = cursor.get();
        cursor.set(index + 1);
        let Some(window) = windows.get(index) else {
            return Ok(text);
        };
        if window.kind == 0.0 {
            return Ok(text);
        }
        let (head, tail) = offsets(js, &text, *window)?;
        slice(js, &text, Window { head, tail, ..*window }, MARKER)
    })?;
    js.record(&[
        ("before", js.number(*before)),
        ("after", js.number(*after)),
        ("cut", cut),
    ])
}

fn points<J: Js>(js: J, text: &J::Value) -> JsResult<J, impl Iterator<Item = usize>> {
    let value = sync_policy::encode(js, text.clone())?;
    let units = crate::js_json_utf16::units(value.as_str().unwrap_or_default());
    Ok(char::decode_utf16(units).map(|point| point.map_or(1, char::len_utf16)))
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "validated code-point window"
)]
fn offsets<J: Js>(js: J, text: &J::Value, window: Window) -> JsResult<J, (f64, f64)> {
    let widths: Vec<_> = points(js, text)?.collect();
    let width = |value: usize| f64::from(u32::try_from(value).unwrap_or(u32::MAX));
    let head = widths.iter().take(window.head as usize).sum();
    let tail = widths.iter().rev().take(window.tail as usize).sum();
    Ok((width(head), width(tail)))
}
