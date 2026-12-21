use super::{Adapter, Js, JsResult};

// Rust supplies one operation per stream. The host serializes concurrent
// demands without creating another pair of Rust promises for every item.
impl<J: Js> Adapter<J> {
    pub(super) fn stream_method(self, default_context: J::Value) -> JsResult<J> {
        let js = self.js;
        let owner = self.clone();
        let open = js.function(move |[options, context, _]| {
            let context = if js.is_undefined(&context) {
                default_context.clone()
            } else {
                context
            };
            owner.begin_stream(options, context)
        })?;
        let iterate = js.get_static(&self.api, "iterate")?;
        let close = js.entry("closeHttp", |js, [controller, label, _]| {
            js.call_static(&controller, "abort", &[super::super::stopped(js, &label)?])
        })?;
        let state = js.array(&[self.api.clone(), self.host.clone()])?;
        let classify =
            crate::js_glue::callback::bind_shared(js, "classifyHttp", &state, |js, [state, bridge, error]| {
                Self::classify(js, state, &bridge, error)
            })?;
        self.hook("forwardHttpStream", &[open, iterate, classify, close])
    }

    fn classify(js: J, state: J::Value, bridge: &J::Value, error: J::Value) -> JsResult<J> {
        if js.has(bridge, "displayName")?
            && js.truthy(&js.get(&js.get(&js.get_static(bridge, "taskOptions")?, "signal")?, "aborted")?)
            && !js.is_instance(&error, &js.get_static(&js.get_static(&state, "0")?, "ModelError")?)?
        {
            return js.call_static(
                &js.get_static(&state, "1")?,
                "abort",
                &[js.get_static(bridge, "displayName")?, error],
            );
        }
        Ok(error)
    }
}
