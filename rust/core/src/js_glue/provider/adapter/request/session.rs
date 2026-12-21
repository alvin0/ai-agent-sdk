use super::{Build, Js, JsResult};

impl<J: Js> Build<J> {
    // Only a private, configured dual provider has both an immutable
    // connection and a sticky codec for a given model. Public wire protocols
    // and overridden methods always recapture their own admission.
    pub(in crate::js_glue::provider) fn session(&self) -> Option<&crate::provider_http::copilot::Session> {
        self.adapter
            .configured
            .get()?
            .builtin
            .get()
            .then_some(&self.adapter.prepared.as_ref()?.session)
    }

    pub(in crate::js_glue::provider) fn capture(
        &self,
        text: crate::provider_http::copilot::Admission,
        base: String,
    ) -> JsResult<J, std::rc::Rc<crate::provider_http::copilot::Operation>> {
        let js = self.adapter.js;
        let prepared = self
            .adapter
            .prepared
            .as_ref()
            .ok_or_else(|| js.error("Error", "Missing prepared HTTP generation"))?;
        prepared
            .session
            .capture(text, base)
            .map_err(|e| js.error("Error", &e.to_string()))
    }

    pub(in crate::js_glue::provider) fn retained(&self, signal: J::Value) -> JsResult<J, Option<(J::Value, u32)>> {
        let Some(prepared) = &self.adapter.prepared else {
            return Ok(None);
        };
        if let Some(wire) = prepared.wire.get() {
            return Ok(Some(wire.clone()));
        }
        let js = self.adapter.js;
        let wire = self.encode(signal)?;
        if !js.truthy(&js.get_static(&wire, "passthrough")?) {
            return Ok(None);
        }
        let encoded = js.get_static(&wire, "encoded")?;
        let Some(bytes) = js.utf8_bytes(&encoded) else {
            return Ok(None);
        };
        let bytes = crate::js_glue::executor_codec::effect_id(js, &js.number(bytes))?;
        let _ = prepared.wire.set((encoded.clone(), bytes));
        Ok(Some((encoded, bytes)))
    }
}

use super::super::{Adapter, Continuation, Prepared, accounting};
use crate::js_glue::provider::open;
use std::rc::Rc;

impl<J: Js> Build<J> {
    pub(in crate::js_glue::provider) fn remember(
        &self,
        [context, display, hooks]: [&J::Value; 3],
        operation: &Rc<crate::provider_http::copilot::Operation>,
    ) {
        if let Some(prepared) = &self.adapter.prepared
            && self.session().is_some()
        {
            prepared.continuation.get_or_init(|| Continuation {
                request: self.request.clone(),
                context: context.clone(),
                classifier: self.classifier.clone(),
                display: display.clone(),
                hooks: hooks.clone(),
                operation: operation.clone(),
            });
        }
    }
}

impl<J: Js> Adapter<J> {
    // RetryingAdapter reuses the logical request and its context. Only
    // resume after the synchronous built-in encoder has committed its wire.
    // Re-run endpoint routing (including observers) on every dispatch.
    pub(in crate::js_glue::provider::adapter) fn resume(
        &self,
        prepared: &Prepared<J::Value>,
        options: &J::Value,
        context: &J::Value,
    ) -> JsResult<J, Option<J::Value>> {
        let js = self.js;
        let Some(saved) = prepared.continuation.get() else {
            return Ok(None);
        };
        let Some((encoded, bytes)) = prepared.wire.get() else {
            return Ok(None);
        };
        if !self.configured.get().is_some_and(|config| config.builtin.get())
            || !js.equal(&saved.context, context)
            || !js.equal(&js.get_static(&saved.request, "options")?, options)
        {
            return Ok(None);
        }
        accounting(js, context)?;
        let setup = open::Admission {
            input: js.undefined(),
            connection: prepared.generation.connection.clone(),
            context: context.clone(),
            display_name: saved.display.clone(),
            signal: js.get_static(options, "signal")?,
        };
        let build = Build {
            adapter: self.clone(),
            request: saved.request.clone(),
            classifier: saved.classifier.clone(),
            body: prepared.retained.clone(),
            session: crate::provider_http::PreparedBody::retained(*bytes),
        };
        open::resume(
            js,
            setup,
            (saved.hooks.clone(), build),
            (saved.operation.clone(), encoded.clone()),
        )
        .map(Some)
    }
}
