use super::{Js, JsResult, Records, bind_callback};
use crate::js_glue::agent::sync_iterator;

impl<J: Js> Records<J> {
    pub(super) fn objective(&self, message: J::Value) -> JsResult<J> {
        let js = self.js;
        let iterator = sync_iterator(js, &js.get(&message, "content")?)?;
        let state = js.record(&[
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
                js.get(&self.get("limits")?, "maxItemChars")?,
                effect,
            ],
        )
    }

    pub(super) fn next_original(&self, state: &J::Value) -> JsResult<J> {
        let js = self.js;
        let originals = js.get(state, "originals")?;
        let reflect = js.global_value("Reflect")?;
        let mut index = js.numeric(&js.get(state, "cursor")?).unwrap_or_default();
        while index < js.numeric(&js.get(&originals, "length")?).unwrap_or_default() {
            let key = js.number(index);
            let present = js.truthy(&js.call(&reflect, "has", &[originals.clone(), key.clone()])?);
            index += 1.0;
            js.set(state, "cursor", &js.number(index))?;
            if present {
                return self.objective(js.call(&reflect, "get", &[originals, key])?);
            }
        }
        Ok(js.null())
    }
}

fn append<J: Js>(js: J, state: &J::Value, parts: &J::Value) -> JsResult<J, ()> {
    if js.nullish(parts) {
        return Ok(());
    }
    let separator = if js.equal(&js.get(parts, "0")?, &js.number(0.0)) {
        ""
    } else {
        "\n"
    };
    let head = js.call(
        &js.get(state, "current")?,
        "slice",
        &[js.number(0.0), js.get(parts, "1")?],
    )?;
    let prefix = js.call(&js.string(separator), "concat", &[head])?;
    let chunk = js.record(&[("prefix", prefix), ("marker", js.get(parts, "2")?)])?;
    js.call(&js.get(state, "chunks")?, "push", &[chunk])?;
    Ok(())
}

fn next<J: Js>(js: J, state: &J::Value, payload: &J::Value) -> JsResult<J> {
    append(js, state, payload)?;
    let iterator = js.get(state, "iterator")?;
    loop {
        let block = js.call(&iterator, "next", &[])?;
        if js.truthy(&js.get(&block, "done")?) {
            js.set(state, "done", &js.boolean(true))?;
            return Ok(js.null());
        }
        let value = js.get(&block, "value")?;
        if js.equal(&js.get(&value, "type")?, &js.string("text")) {
            let current = js.get(&value, "text")?;
            js.set(state, "current", &current)?;
            return js.get(&current, "length");
        }
    }
}

fn finish<J: Js>(js: J, state: &J::Value, payload: &J::Value) -> JsResult<J> {
    let marker = js.get(payload, "0")?;
    append(js, state, &js.get(payload, "1")?)?;
    if !js.truthy(&js.get(state, "done")?) {
        js.opt_call(&js.get(state, "iterator")?, "return", &[])?;
    }
    let mut text = Vec::new();
    for row in js.elements(&js.get(state, "chunks")?)? {
        let tail = js.call(&marker, "slice", &[js.number(0.0), js.get(&row, "marker")?])?;
        text.push(js.call(&js.get(&row, "prefix")?, "concat", &[tail])?);
    }
    js.call(&js.array(&text)?, "join", &[js.string("")])
}
