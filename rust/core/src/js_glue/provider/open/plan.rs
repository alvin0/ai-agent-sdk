use super::{Js, JsResult, Open};

impl<J: Js> Open<J> {
    pub(super) fn plan(&self, provider: J::Value, model: J::Value, limits: &J::Value) -> JsResult<J> {
        let js = self.js;
        let headers = js.get_static(&self.connection, "headers")?;
        let headers = js.call(&js.global_value("Object")?, "entries", &[headers])?;
        let facts = js.record_static(&[
            ("pipeline", self.pipeline.clone()),
            ("provider", provider),
            ("model", model),
            ("displayName", self.display_name.clone()),
            ("transportLimits", limits.clone()),
            ("headers", headers),
            (
                "sensitiveHeaderNames",
                js.get_static(&self.connection, "sensitiveHeaderNames")?,
            ),
            (
                "logRequest",
                js.boolean(self.build.is_none() && !js.is_undefined(&js.get_static(&self.input, "observeRequest")?)),
            ),
            (
                "admission",
                js.boolean(!js.is_undefined(&js.opt_get_static(&self.context, "startProviderAttempt")?)),
            ),
            (
                "errorCode",
                js.boolean(match &self.build {
                    Some(build) => !js.is_undefined(&build.classifier),
                    None => !js.is_undefined(&js.get_static(&self.input, "errorCode")?),
                }),
            ),
        ])?;
        js.record_static(&[("bridgeRequest", facts)])
    }
}
