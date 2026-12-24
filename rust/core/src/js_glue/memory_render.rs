use super::{Js, JsResult, iterable, model_metadata, number_or};
use crate::memory::{MEMORY_RENDER_CLOSING, MEMORY_RENDER_PREAMBLE, MemoryRenderRows, config::DEFAULT_INJECTED};

pub(super) fn render<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let records = js.get_static(args, "0")?;
    let max = number_or(js, js.get_static(args, "1")?, f64::from(DEFAULT_INJECTED));
    let integer = js.call_static(&js.global_value("Number")?, "isInteger", std::slice::from_ref(&max))?;
    if !js.truthy(&integer)
        || model_metadata::compare(js, max.clone(), js.number(256.0))? == Some(std::cmp::Ordering::Less)
    {
        return Err(js.error("RangeError", "agent memory render maxChars must be an integer >= 256"));
    }
    let items = model_metadata::array_copy(js, js.call_static(&records, "values", &[])?)?;
    if js.numeric(&js.get_static(&items, "length")?) == Some(0.0) {
        return Ok(js.string(""));
    }
    let preamble = js.string(MEMORY_RENDER_PREAMBLE);
    let closing = js.string(MEMORY_RENDER_CLOSING);
    let remaining = model_metadata::number(js, max)? - length(js, &preamble)? - length(js, &closing)? - 2.0;
    let items = order(js, &items)?;
    let layout = layout(js, &items)?;
    let plan =
        MemoryRenderRows::from_layout(remaining, &layout).map_err(|error| js.error("Error", &error.to_string()))?;
    let mut escaped = vec![None; items.len()];
    let windows = plan.fit(|index| escape_row(js, index, &items, &mut escaped))?;
    let mut lines = vec![preamble];
    for &[index, head, tail, kind] in windows.as_chunks::<4>().0 {
        lines.push(line(js, (&items, &escaped), [index, head, tail, kind])?);
    }
    lines.push(closing);
    js.call_static(&js.array(&lines)?, "join", &[js.string("\n")])
}

fn order<J: Js>(js: J, items: &J::Value) -> JsResult<J, Vec<J::Value>> {
    let groups = js.new_instance("Map", &[])?;
    iterable::for_each(js, items, |item| {
        let kind = js.get_static(&item, "kind")?;
        let existing = js.call_static(&groups, "get", std::slice::from_ref(&kind))?;
        if js.is_undefined(&existing) {
            js.call_static(&groups, "set", &[kind, js.array(&[item])?])?;
        } else {
            js.call_static(&existing, "push", &[item])?;
        }
        Ok(())
    })?;
    let compare = js.function(move |[left, right, _]| {
        let date = js.get_static(&left, "createdAt")?;
        let compare = js.get_static(&date, "localeCompare")?;
        js.invoke(&compare, &date, &[js.get_static(&right, "createdAt")?])
    })?;
    let mut ordered = Vec::new();
    let buckets = model_metadata::array_copy(js, js.call_static(&groups, "values", &[])?)?;
    for bucket in js.elements(&buckets)? {
        let sorted = js.call_static(&bucket, "sort", std::slice::from_ref(&compare))?;
        ordered.extend(js.elements(&sorted)?);
    }
    Ok(ordered)
}

fn layout<J: Js>(js: J, items: &[J::Value]) -> JsResult<J, Vec<f64>> {
    let mut facts = Vec::new();
    for item in items {
        let kind = js.get_static(item, "kind")?;
        let kind = match js.text(&kind).as_deref() {
            Some("objective") => 0.0,
            Some("constraint") => 1.0,
            Some("decision") => 2.0,
            Some("fact") => 3.0,
            Some("progress") => 4.0,
            Some("next-step") => 5.0,
            _ => f64::NAN,
        };
        let kind_length = length(js, &js.get_static(item, "kind")?)?;
        let id_length = length(js, &js.get_static(item, "id")?)?;
        facts.extend([kind, 7.0 + kind_length + id_length]);
    }
    Ok(facts)
}

fn escape_row<J: Js>(js: J, position: u32, items: &[J::Value], escaped: &mut [Option<J::Value>]) -> JsResult<J, u32> {
    let position = usize::try_from(position).map_err(|_| invalid(js))?;
    let row = items.get(position).ok_or_else(|| invalid(js))?;
    let slot = escaped.get_mut(position).ok_or_else(|| invalid(js))?;
    let content = js.get_static(row, "content")?;
    let text = js.call_static(&js.global_value("JSON")?, "stringify", &[content])?;
    let width = length(js, &text)?;
    *slot = Some(text);
    index(js, width)
}

fn line<J: Js>(
    js: J,
    (items, escaped): (&[J::Value], &[Option<J::Value>]),
    [position, head, tail, kind]: [f64; 4],
) -> JsResult<J> {
    let position = usize::try_from(index(js, position)?).map_err(|_| invalid(js))?;
    let item = items.get(position).ok_or_else(|| invalid(js))?;
    let text = escaped
        .get(position)
        .and_then(Option::as_ref)
        .ok_or_else(|| invalid(js))?;
    let text = window(js, text, [head, tail, kind])?;
    js.call_static(
        &js.string("- "),
        "concat",
        &[
            js.get_static(item, "kind")?,
            js.string(" ["),
            js.get_static(item, "id")?,
            js.string("]: "),
            text,
        ],
    )
}

fn window<J: Js>(js: J, text: &J::Value, [head, tail, kind]: [f64; 3]) -> JsResult<J> {
    if kind == 0.0 {
        return Ok(text.clone());
    }
    let start = js.call_static(text, "slice", &[js.number(0.0), js.number(head)])?;
    if kind == 1.0 {
        return Ok(start);
    }
    let end = js.call_static(text, "slice", &[js.number(length(js, text)? - tail)])?;
    js.call_static(&start, "concat", &[js.string("…"), end])
}

fn length<J: Js>(js: J, value: &J::Value) -> JsResult<J, f64> {
    model_metadata::number(js, js.get_static(value, "length")?)
}

fn invalid<J: Js>(js: J) -> J::Error {
    js.error("Error", "invalid memory render metadata")
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "Validated u32 index"
)]
fn index<J: Js>(js: J, value: f64) -> JsResult<J, u32> {
    if (0.0..=f64::from(u32::MAX)).contains(&value) && value.fract() == 0.0 {
        Ok(value as u32)
    } else {
        Err(invalid(js))
    }
}
