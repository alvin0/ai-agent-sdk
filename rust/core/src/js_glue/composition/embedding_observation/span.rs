use super::{Js, JsResult, Observer, from_ref};

/// Detached record, backend receiver and captured end callback.
type OpenSpan<V> = (V, V, V);

impl<J: Js> Observer<J> {
    // A backend span is untrusted. Validate and detach its public data once,
    // retaining the observed method and receiver privately for terminal delivery.
    pub(super) fn open_span(&self, input: &J::Value) -> JsResult<J, OpenSpan<J::Value>> {
        let js = self.js;
        if !self.noop()? {
            let result = self.backend_span(input);
            match result {
                Ok(Some(span)) => return Ok(span),
                Err(error) => {
                    js.caught(error)?;
                }
                Ok(None) => {}
            }
        }
        let span = self.hook("createCoreSpan", from_ref(input))?;
        Ok((span.clone(), span.clone(), js.get_static(&span, "end")?))
    }

    fn backend_span(&self, input: &J::Value) -> JsResult<J, Option<OpenSpan<J::Value>>> {
        let js = self.js;
        let value = js.call(&self.port, "openSpan", from_ref(input))?;
        let port = crate::js_glue::observation_port::Port {
            js,
            api: self.hooks.clone(),
        };
        let Some(capture) = port.read_span_using(value, |fields| snapshot(js, &port.api, fields))? else {
            return Ok(None);
        };
        let snapshot = crate::js_glue::sync_policy::decode(js, capture.packet)?;
        let run_id = js.get_static(&js.get_static(&snapshot, "correlation")?, "runId")?;
        if !js.equal(&run_id, &js.get_static(input, "runId")?) {
            return Ok(None);
        }
        self.hook("deepFreeze", &[snapshot])
            .map(|span| Some((span, capture.input, capture.end)))
    }
}

// The key list is constant for every span and belongs to the private hook
// table. Only plain data can be read in bulk. All live objects still use
// the policy's ordered field requests, including its validation stops.
fn snapshot<J: Js>(js: J, hooks: &J::Value, fields: &J::Value) -> JsResult<J, Option<serde_json::Value>> {
    use crate::js_glue::{Type, callback::slot};
    let capture = js.get_object_static(hooks, "snapshotPlain")?;
    if js.type_of(&capture) != Type::Function {
        return Ok(None);
    }
    let mut keys = slot(js, hooks, "spanReadKeys")?;
    if js.is_undefined(&keys) {
        let names = ["traceId", "spanId", "parentSpanId", "runId"]
            .into_iter()
            .chain(crate::observation::validation::OPTIONAL_CORRELATION)
            .map(|name| js.string(name))
            .collect::<Vec<_>>();
        keys = js.freeze_object(js.array(&names)?)?;
        js.set_static(hooks, "spanReadKeys", &keys)?;
    }
    let encoded = match js.invoke(&capture, &js.undefined(), &[fields.clone(), keys]) {
        Ok(raw) => raw,
        Err(error) => {
            js.caught(error)?;
            return Ok(None);
        }
    };
    Ok(js
        .text(&encoded)
        .and_then(|s| serde_json::from_str(&crate::js_json_utf16::encode(&s)).ok()))
}
