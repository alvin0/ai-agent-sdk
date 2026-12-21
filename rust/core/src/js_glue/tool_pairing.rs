mod normalize;
pub(super) use normalize::normalize;

use super::{Js, JsResult, iterable, model_metadata};
use crate::memory::compactable_prefix_with_estimates;

pub(super) fn encode<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let messages = js.get_static(args, "0")?;
    let ids = js.new_instance("Map", &[])?;
    let mut words = Vec::new();
    let mut row = 0_u32;
    while f64::from(row) < width(js, &messages)? {
        capture_row(js, &ids, (row, &js.get(&messages, &row.to_string())?), &mut words)?;
        row += 1;
    }
    let values: Vec<_> = words.into_iter().map(|word| js.number(f64::from(word))).collect();
    js.array(&values)
}

fn capture_row<J: Js>(
    js: J,
    ids: &J::Value,
    (row, message): (u32, &J::Value),
    words: &mut Vec<u32>,
) -> JsResult<J, ()> {
    let start = words.len();
    let source = js.get_static(message, "source")?;
    let tool_source = js.equal(&js.get_static(&source, "kind")?, &js.string("tool"));
    let mut block_index = 0;
    while f64::from(block_index) < width(js, &js.get_static(message, "content")?)? {
        let block = js.get(&js.get_static(message, "content")?, &block_index.to_string())?;
        let index = block_index;
        block_index += 1;
        if pair_kind(js, &block)?.is_none() {
            continue;
        }
        if words.len() == start {
            header(js, ids, (row, message), words)?;
        }
        let kind = u32::from(!js.equal(&js.get_static(&block, "type")?, &js.string("tool-call")));
        let id = js.get_static(&block, if kind == 0 { "id" } else { "toolCallId" })?;
        words.extend([kind, handle(js, ids, id)?, index]);
    }
    if words.len() == start {
        if tool_source {
            header(js, ids, (row, message), words)?;
        }
    } else {
        let size = (words.len() - start - 4) / 3;
        if let Some(count) = words.get_mut(start + 3) {
            *count = size_of(js, size)?;
        }
    }
    Ok(())
}

fn header<J: Js>(js: J, ids: &J::Value, (row, message): (u32, &J::Value), words: &mut Vec<u32>) -> JsResult<J, ()> {
    let source = js.get_static(message, "source")?;
    let assistant = js.equal(&js.get_static(message, "role")?, &js.string("assistant"));
    let tool = js.equal(&js.get_static(&source, "kind")?, &js.string("tool"));
    let flags = u32::from(assistant) | (u32::from(tool) << 1);
    let id = if tool {
        handle(js, ids, js.get_static(&source, "callId")?)?
    } else {
        0
    };
    words.extend([row, flags, id, 0]);
    Ok(())
}

pub(super) fn prefix<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let surface = js.get_static(args, "0")?;
    if width(js, &surface)? < 2.0 {
        return js.array(&[]);
    }
    let retain = js.get_static(args, "1")?;
    let measured = js.get_static(args, "2")?;
    let estimate = js.get_static(args, "3")?;
    let cost = js.is_undefined(&measured).then_some(estimate);
    let estimates = if js.nullish(&measured) {
        js.new_instance("Float64Array", &[js.get_static(&surface, "length")?])?
    } else {
        measured
    };
    let blocks = prefix_blocks(js, &surface, &estimates, cost.as_ref())?;
    let length = u32_value(js, js.get_static(&estimates, "length")?)?;
    let estimates = (0..usize::try_from(length).map_err(|_| js.error("RangeError", "Invalid estimate count"))?)
        .map(|index| model_metadata::number(js, js.get(&estimates, &index.to_string())?));
    let retain = model_metadata::number(js, retain)?;
    let length = compactable_prefix_with_estimates(estimates, &blocks, retain, |error| {
        js.error("Error", &error.to_string())
    })?;
    let sliced = js.call_static(&surface, "slice", &[js.number(0.0), js.number(f64::from(length))])?;
    js.call_static(&js.global_value("Object")?, "freeze", &[sliced])
}

fn prefix_blocks<J: Js>(
    js: J,
    surface: &J::Value,
    estimates: &J::Value,
    measure: Option<&J::Value>,
) -> JsResult<J, Vec<u32>> {
    let ids = js.new_instance("Map", &[])?;
    let mut blocks = Vec::new();
    let mut row = 0_u32;
    while f64::from(row) < width(js, surface)? {
        let node = js.get(surface, &row.to_string())?;
        let message = js.get_static(&node, "message")?;
        let content = js.get_static(&message, "content")?;
        let mut tokens = 0.0;
        iterable::for_each(js, &content, |block| {
            tokens += block_tokens(js, measure, &block)?;
            append_pair(js, &ids, (row, &block), &mut blocks)
        })?;
        if measure.is_some() {
            js.set(estimates, &row.to_string(), &js.number(4.0 + tokens))?;
        }
        row += 1;
    }
    Ok(blocks)
}

fn append_pair<J: Js>(js: J, ids: &J::Value, (row, block): (u32, &J::Value), words: &mut Vec<u32>) -> JsResult<J, ()> {
    if js.equal(&js.get_static(block, "type")?, &js.string("tool-call")) {
        words.extend([row, handle(js, ids, js.get_static(block, "id")?)?, 0]);
    }
    if js.equal(&js.get_static(block, "type")?, &js.string("tool-result")) {
        words.extend([row, handle(js, ids, js.get_static(block, "toolCallId")?)?, 1]);
    }
    Ok(())
}

fn pair_kind<J: Js>(js: J, block: &J::Value) -> JsResult<J, Option<u32>> {
    if js.equal(&js.get_static(block, "type")?, &js.string("tool-call")) {
        Ok(Some(0))
    } else if js.equal(&js.get_static(block, "type")?, &js.string("tool-result")) {
        Ok(Some(1))
    } else {
        Ok(None)
    }
}

fn block_tokens<J: Js>(js: J, measure: Option<&J::Value>, block: &J::Value) -> JsResult<J, f64> {
    if let Some(measure) = measure {
        let value = js.invoke(measure, &js.undefined(), std::slice::from_ref(block))?;
        model_metadata::number(js, value)
    } else {
        Ok(0.0)
    }
}

fn handle<J: Js>(js: J, ids: &J::Value, id: J::Value) -> JsResult<J, u32> {
    let previous = js.call_static(ids, "get", std::slice::from_ref(&id))?;
    if !js.is_undefined(&previous) {
        return u32_value(js, previous);
    }
    let next = js.get_static(ids, "size")?;
    js.call_static(ids, "set", &[id, next.clone()])?;
    u32_value(js, next)
}

fn width<J: Js>(js: J, list: &J::Value) -> JsResult<J, f64> {
    model_metadata::number(js, js.get_static(list, "length")?)
}

fn size_of<J: Js>(js: J, size: usize) -> JsResult<J, u32> {
    u32::try_from(size).map_err(|_| js.error("RangeError", "Tool pairing metadata is too large"))
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "Validated u32 index"
)]
fn u32_value<J: Js>(js: J, value: J::Value) -> JsResult<J, u32> {
    let number = js
        .numeric(&value)
        .filter(|number| (0.0..=f64::from(u32::MAX)).contains(number) && number.fract() == 0.0)
        .ok_or_else(|| js.error("RangeError", "Invalid tool pairing index"))?;
    Ok(number as u32)
}
