//! Cache the immutable transport and exact wire of a prepared generation.
//! Adapter callbacks and their receivers stay in the host.
use super::{Js, JsResult, open, values::json_value};
use crate::provider_http::{PreparedBody, copilot};
use std::{cell::OnceCell, rc::Rc};

struct Prepared<V> {
    api: V,
    hooks: V,
    body: PreparedBody,
    session: copilot::Session,
    wire: OnceCell<(V, u32)>,
}

/// One send bound to a shared prepared generation.
pub(super) struct Build<J: Js> {
    js: J,
    input: J::Value,
    prepared: Rc<Prepared<J::Value>>,
    /// Optional provider classification callback.
    pub(super) classifier: J::Value,
    /// Whether the provider chooses between two wire protocols.
    pub(super) dual: bool,
}

/// Bind the lifetime of the wire cache to one prepared generation.
pub(super) fn driver<J: Js>(js: J, args: &J::Value, hooks: J::Value) -> JsResult<J> {
    let prepared = Rc::new(Prepared {
        api: js.get_static(args, "0")?,
        hooks,
        body: PreparedBody::default(),
        session: copilot::Session::default(),
        wire: OnceCell::default(),
    });
    js.function(move |[input, pipeline, dual]| {
        let build = Build {
            js,
            prepared: prepared.clone(),
            dual: js.truthy(&dual),
            classifier: js.get_static(&input, "errorCode")?,
            input,
        };
        build.open(pipeline)
    })
}

impl<J: Js> Build<J> {
    fn open(self, pipeline: J::Value) -> JsResult<J> {
        let js = self.js;
        let input = &self.input;
        let setup = open::Admission {
            input: input.clone(),
            connection: js.get_static(input, "connection")?,
            context: js.get_static(input, "context")?,
            display_name: js.get_static(input, "displayName")?,
            signal: js.get_static(input, "signal")?,
        };
        let provider = js.get_static(input, "provider")?;
        let model = js.get_static(input, "model")?;
        let limits = js.get_static(&pipeline, "limits")?;
        let idle = js.get_static(&limits, "idleTimeoutMs")?;
        let bounds = json_value(js, js.get_static(&pipeline, "bounds")?)?;
        let pipeline = open::Pipeline {
            bounds: &bounds,
            idle,
            codec: js.get_static(&pipeline, "codec")?,
        };
        let hooks = self.prepared.hooks.clone();
        open::prepared(js, setup, (pipeline, hooks, provider, model), self)
    }

    /// Borrow the host API and shared encoded body for an attempt.
    pub(super) fn resources(&self) -> (PreparedBody, J::Value) {
        (self.prepared.body.clone(), self.prepared.api.clone())
    }

    /// Resolve the endpoint only after the body has been built.
    pub(super) fn path(&self) -> JsResult<J> {
        self.js.get_static(&self.input, "path")
    }

    /// Invoke the generation codec with the active cancellation signal.
    pub(super) fn encode(&self, signal: J::Value) -> JsResult<J> {
        self.js.call_static(&self.input, "body", &[signal])
    }

    /// Release the host copy of a serialized body.
    pub(super) fn release(&self) -> JsResult<J> {
        self.js.call_static(&self.input, "releaseSerializedBody", &[])
    }

    /// Reuse an operation only for an identical transport configuration.
    pub(super) fn session(&self) -> &copilot::Session {
        &self.prepared.session
    }

    /// Prepare the selected transport and retain its settings.
    pub(super) fn capture(&self, text: copilot::Admission, base: String) -> JsResult<J, Rc<copilot::Operation>> {
        self.session()
            .capture(text, base)
            .map_err(|e| self.js.error("Error", &e.to_string()))
    }

    /// Return an already serialized host body with its exact UTF-8 size.
    pub(super) fn retained(&self, signal: J::Value) -> JsResult<J, Option<(J::Value, u32)>> {
        if let Some(wire) = self.prepared.wire.get() {
            return Ok(Some(wire.clone()));
        }
        let js = self.js;
        let wire = self.encode(signal)?;
        if !js.truthy(&js.get_static(&wire, "passthrough")?) {
            return Ok(None);
        }
        let encoded = js.get_static(&wire, "encoded")?;
        let Some(bytes) = js.utf8_bytes(&encoded) else {
            return Ok(None);
        };
        let bytes = crate::js_glue::executor_codec::effect_id(js, &js.number(bytes))?;
        let _ = self.prepared.wire.set((encoded.clone(), bytes));
        Ok(Some((encoded, bytes)))
    }
}
