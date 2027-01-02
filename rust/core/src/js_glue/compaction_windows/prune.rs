use super::{Js, JsResult, Type, number};
use crate::{
    js_glue::{iterable, sync_policy},
    run_engine::compaction_prune::{Plan, point_count},
};
use std::cell::Cell;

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
        .into_iter()
        .map(|text| {
            let encoded = sync_policy::encode(js, text)?;
            point_count(encoded.as_str().unwrap_or_default())
                .map_err(|_| js.error("RangeError", "Tool result text is too large"))
        })
        .collect::<JsResult<J, Vec<_>>>()?;
    let Some(plan) = Plan::new(max, &lengths).map_err(|_| js.error("Error", "invalid compaction window metadata"))?
    else {
        return Ok(js.null());
    };
    let (before, after) = (plan.before, plan.after);
    let cursor = Cell::new(0);
    let cut = js.function(move |[text, _, _]| {
        let index = cursor.get();
        cursor.set(index + 1);
        let encoded = sync_policy::encode(js, text.clone())?;
        let replacement = plan
            .cut(index, encoded.as_str().unwrap_or_default())
            .map_err(|_| js.error("RangeError", "Tool result text is too large"))?;
        match replacement {
            None => Ok(text),
            Some(value) => sync_policy::decode(js, serde_json::Value::String(value)),
        }
    })?;
    js.record(&[("before", js.number(before)), ("after", js.number(after)), ("cut", cut)])
}
