use super::{Js, JsResult, Runtime, freeze, runtime_limits};

use crate::provider_http::policy::{fits_plain, runtime};
use std::collections::BTreeMap;

pub(in crate::js_glue::provider) fn install_copilot<J: Js>(
    js: J,
    hooks: &J::Value,
    fields: BTreeMap<String, J::Value>,
) -> JsResult<J> {
    let captured = Runtime { js, hooks }.copilot(fields)?;
    super::super::adapter::owned::install(js, hooks, captured)
}

impl<J: Js> Runtime<'_, J> {
    pub(super) fn copilot(&self, mut input: BTreeMap<String, J::Value>) -> JsResult<J, Vec<(&'static str, J::Value)>> {
        let js = self.js;
        // The handoff already owns the exact fields. Keep the policy's capture
        // order distinct from its output order without serializing slot IDs.
        let mut config = Vec::with_capacity(runtime::REQUIRED.len() + runtime::OPTIONS.len());
        for (key, mode) in runtime::REQUIRED {
            let value = input.remove(key).unwrap_or_else(|| js.undefined());
            let field = if mode == "auth" {
                freeze(js, value)?
            } else {
                self.validate(&mut js.undefined(), (key, mode), value)?
            };
            config.push((key, field));
        }
        let plain = js.call_static(self.hooks, "plainData", &[])?;
        let mut captured = BTreeMap::new();
        for (key, mode) in runtime::methods().chain(runtime::data_fields()) {
            let Some(value) = input.remove(key).filter(|v| !js.is_undefined(v)) else {
                continue;
            };
            let field = match mode {
                "method" if key == "discoverModels" => self.discovery(value)?,
                "method" | "raw" => value,
                "transport" => self.transport(value)?,
                "json" => self.copilot_json(&plain, key, value)?,
                _ => self.validate(&mut js.undefined(), (key, mode), value)?,
            };
            captured.insert(key, field);
        }
        for &(key, _) in runtime::OPTIONS {
            if let Some(field) = captured.remove(key) {
                config.push((key, field));
            }
        }
        Ok(config)
    }

    // Only the private install handoff can reach this method. The adapter
    // supplies COPILOT_TRANSPORT_HEADERS, a frozen literal of primitive
    // strings. Never share endpoint, credential or user header layers.
    fn transport(&self, value: J::Value) -> JsResult<J> {
        let js = self.js;
        let prior = crate::js_glue::callback::slot(js, self.hooks, "copilotTransport")?;
        if !js.is_undefined(&prior) && js.equal(&js.get_static(&prior, "0")?, &value) {
            return js.get_static(&prior, "1");
        }
        let headers = super::headers(js, self.hooks, value.clone(), "transport")?;
        // SnapshotConfiguration exposes the spread as an ordinary object.
        let copy = js.object()?;
        js.spread(&copy, headers)?;
        let headers = freeze(js, copy)?;
        let pair = js.array(&[value, headers.clone()])?;
        js.set_static(self.hooks, "copilotTransport", &freeze(js, pair)?)?;
        Ok(headers)
    }

    fn copilot_json(&self, plain: &J::Value, key: &'static str, value: J::Value) -> JsResult<J> {
        let js = self.js;
        let wrapped = js.record_static(&[(key, value.clone())])?;
        let packet = js.call_static(plain, "snapshotPlain", &[wrapped])?;
        if let Some(text) = js.text(&packet)
            && fits_plain(&text, runtime_limits())
        {
            let reply = js.string(&format!("[{text},true]"));
            let object = js.call_static(plain, "materialize", &[reply])?;
            return js.get_static(&object, key);
        }
        self.validate(&mut js.undefined(), (key, "json"), value)
    }
}
