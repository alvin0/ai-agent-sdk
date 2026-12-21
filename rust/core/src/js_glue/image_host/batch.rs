//! Count occurrences, not identities. Re-read the live graph during rendering:
//! a placeholder callback is allowed to edit subsequent blocks.
use super::{Images, Js, JsResult, Type};
use crate::js_glue::callback::bind_shared;

fn container<J: Js>(js: J, row: &J::Value) -> JsResult<J, bool> {
    for kind in ["tool-result", "native-tool-call"] {
        if js.equal(&js.get_static(row, "type")?, &js.string(kind)) {
            return Ok(true);
        }
    }
    Ok(false)
}

pub(super) fn child<J: Js>(js: J, [row, api, _]: [J::Value; 3]) -> JsResult<J> {
    Ok(js.number(count(js, &api, &row)?))
}

fn count<J: Js>(js: J, api: &J::Value, row: &J::Value) -> JsResult<J, f64> {
    let mut total = 0.;
    if js.is_array(row)? {
        let result = js.call_static(api, "sum", std::slice::from_ref(row))?;
        return Ok(js.numeric(&result).unwrap_or_default());
    } else if js.type_of(row) == Type::Object {
        if js.equal(&js.get_static(row, "type")?, &js.string("image")) {
            return Ok(1.);
        }
        let content = js.get_static(row, "content")?;
        if js.is_array(&content)? {
            if js.is_undefined(&js.get_static(row, "type")?) || container(js, row)? {
                return count(js, api, &content);
            }
        } else if js.has(row, "message")? && !js.is_undefined(&js.get_static(row, "message")?) {
            total += count(js, api, &js.get_static(row, "message")?)?;
            let result = js.get_static(row, "result")?;
            if js.is_array(&js.opt_get_static(&result, "additionalContext")?)? {
                total += count(js, api, &js.get_static(&result, "additionalContext")?)?;
            }
        }
    }
    Ok(total)
}

impl<J: Js> Images<J> {
    pub(super) fn total(&self, input: &J::Value) -> JsResult<J, f64> {
        count(self.js, &self.api, input)
    }

    pub(super) fn replace(&self, name: &str, source: J::Value, limit: f64) -> JsResult<J, (J::Value, Vec<f64>)> {
        let js = self.js;
        let deltas = js.array(&[])?;
        let state = js.record_static(&[
            ("api", self.api.clone()),
            ("policy", self.policy.clone()),
            ("cache", self.projection_cache()?),
            ("limit", js.number(limit.floor())),
            ("deltas", deltas.clone()),
        ])?;
        let value = if name == "messages" {
            let map = bind_shared(js, "image-message", &state, message)?;
            self.freeze(js.call_static(&source, "map", &[map])?)?
        } else {
            let output = message(js, [state, js.get_static(&source, "message")?, js.undefined()])?;
            if js.equal(&output, &js.get_static(&source, "message")?) {
                source
            } else {
                self.api("freezeEvent", &[source, output])?
            }
        };
        let values = js
            .elements(&deltas)?
            .iter()
            .map(|n| js.numeric(n).unwrap_or_default())
            .collect();
        Ok((value, values))
    }
}

fn message<J: Js>(js: J, [state, row, _]: [J::Value; 3]) -> JsResult<J> {
    let content = blocks(js, &state, &js.get_static(&row, "content")?)?;
    if js.equal(&content, &js.get_static(&row, "content")?) {
        return Ok(row);
    }
    js.call_static(
        &js.get_static(&state, "api")?,
        "freezeWithContent",
        &[row, content, js.boolean(false)],
    )
}

fn blocks<J: Js>(js: J, state: &J::Value, input: &J::Value) -> JsResult<J> {
    let frame = js.record_static(&[("state", state.clone()), ("copied", js.boolean(false))])?;
    let map = bind_shared(js, "image-block", &frame, block)?;
    let output = js.call_static(input, "map", &[map])?;
    if js.truthy(&js.get_static(&frame, "copied")?) {
        js.call_static(&js.global_value("Object")?, "freeze", &[output])
    } else {
        Ok(input.clone())
    }
}

fn block<J: Js>(js: J, [frame, row, _]: [J::Value; 3]) -> JsResult<J> {
    let state = js.get_static(&frame, "state")?;
    if js.equal(&js.get_static(&row, "type")?, &js.string("image")) {
        let deltas = js.get_static(&state, "deltas")?;
        let length = js.get_static(&deltas, "length")?;
        if js.numeric(&length) >= js.numeric(&js.get_static(&state, "limit")?) {
            return Ok(row);
        }
        let host = Images {
            js,
            api: js.get_static(&state, "api")?,
            policy: js.get_static(&state, "policy")?,
        };
        let entry = host.cached_placeholder(&js.get_static(&state, "cache")?, row)?;
        js.call_static(&deltas, "push", &[js.get_static(&entry, "delta")?])?;
        js.set_static(&frame, "copied", &js.boolean(true))?;
        return js.get_static(&entry, "placeholder");
    }
    if container(js, &row)? {
        let nested = blocks(js, &state, &js.get_static(&row, "content")?)?;
        if !js.equal(&nested, &js.get_static(&row, "content")?) {
            js.set_static(&frame, "copied", &js.boolean(true))?;
            return js.call_static(
                &js.get_static(&state, "api")?,
                "freezeWithContent",
                &[row, nested, js.boolean(true)],
            );
        }
    }
    Ok(row)
}
