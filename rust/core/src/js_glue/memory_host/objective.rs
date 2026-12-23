use super::{Js, JsResult, Records, bind_callback};
use crate::js_glue::agent::sync_iterator;

impl<J: Js> Records<J> {
    pub(super) fn objective(&self, message: J::Value) -> JsResult<J> {
        let js = self.js;
        let iterator = sync_iterator(js, &js.get_static(&message, "content")?)?;
        let state = js.record_static(&[
            ("iterator", iterator),
            ("chunks", js.array(&[])?),
            ("current", js.string("")),
            ("done", js.boolean(false)),
        ])?;
        let effect = bind_callback(js, &state, move |[state, kind, payload]| {
            match js.text(&kind).as_deref() {
                Some("nextText") => next(js, &state, &payload),
                Some("finish") => finish(js, &state, &payload),
                _ => Err(js.error("Error", "Unexpected memory objective effect")),
            }
        })?;
        self.api(
            "memoryConfigPolicy",
            &[
                js.string("objective"),
                js.get_static(&self.get("limits")?, "maxItemChars")?,
                effect,
            ],
        )
    }

    pub(super) fn next_original(&self, state: &J::Value) -> JsResult<J> {
        let js = self.js;
        let originals = js.get_static(state, "originals")?;
        let reflect = js.global_value("Reflect")?;
        let mut index = js.numeric(&js.get_static(state, "cursor")?).unwrap_or_default();
        while index < js.numeric(&js.get_static(&originals, "length")?).unwrap_or_default() {
            let key = js.number(index);
            let present = js.truthy(&js.call_static(&reflect, "has", &[originals.clone(), key.clone()])?);
            index += 1.0;
            js.set_static(state, "cursor", &js.number(index))?;
            if present {
                return self.objective(js.call_static(&reflect, "get", &[originals, key])?);
            }
        }
        Ok(js.null())
    }
}

fn append<J: Js>(js: J, state: &J::Value, parts: &J::Value) -> JsResult<J, ()> {
    if js.nullish(parts) {
        return Ok(());
    }
    let separator = if js.equal(&js.get_static(parts, "0")?, &js.number(0.0)) {
        ""
    } else {
        "\n"
    };
    let head = js.call_static(
        &js.get_static(state, "current")?,
        "slice",
        &[js.number(0.0), js.get_static(parts, "1")?],
    )?;
    let prefix = js.call_static(&js.string(separator), "concat", &[head])?;
    let chunk = js.record_static(&[("prefix", prefix), ("marker", js.get_static(parts, "2")?)])?;
    js.call_static(&js.get_static(state, "chunks")?, "push", &[chunk])?;
    Ok(())
}

fn next<J: Js>(js: J, state: &J::Value, payload: &J::Value) -> JsResult<J> {
    append(js, state, payload)?;
    let iterator = js.get_static(state, "iterator")?;
    loop {
        let block = js.call_static(&iterator, "next", &[])?;
        if js.truthy(&js.get_static(&block, "done")?) {
            js.set_static(state, "done", &js.boolean(true))?;
            return Ok(js.null());
        }
        let value = js.get_static(&block, "value")?;
        if js.equal(&js.get_static(&value, "type")?, &js.string("text")) {
            let current = js.get_static(&value, "text")?;
            js.set_static(state, "current", &current)?;
            return js.get_static(&current, "length");
        }
    }
}

fn finish<J: Js>(js: J, state: &J::Value, payload: &J::Value) -> JsResult<J> {
    let marker = js.get_static(payload, "0")?;
    append(js, state, &js.get_static(payload, "1")?)?;
    if !js.truthy(&js.get_static(state, "done")?) {
        js.opt_call(&js.get_static(state, "iterator")?, "return", &[])?;
    }
    let mut text = Vec::new();
    for row in js.elements(&js.get_static(state, "chunks")?)? {
        let tail = js.call_static(&marker, "slice", &[js.number(0.0), js.get_static(&row, "marker")?])?;
        text.push(js.call_static(&js.get_static(&row, "prefix")?, "concat", &[tail])?);
    }
    js.call_static(&js.array(&text)?, "join", &[js.string("")])
}
