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
        let snapshot = self.hook("snapshotObservationSpan", &[value])?;
        if js.is_undefined(&snapshot) {
            return Ok(None);
        }
        let run_id = js.get_static(&js.get_static(&snapshot, "correlation")?, "runId")?;
        if !js.equal(&run_id, &js.get_static(input, "runId")?) {
            return Ok(None);
        }
        Ok(Some((
            snapshot.clone(),
            snapshot.clone(),
            js.get_static(&snapshot, "end")?,
        )))
    }
}
