use super::{Session, freeze, policy};
use crate::js_glue::{Js, JsResult};
use serde_json::Value;

impl<J: Js> Session<J> {
    #[cfg_attr(target_arch = "wasm32", inline(never))]
    pub(super) fn snapshot(&self) -> JsResult<J> {
        let js = self.js;
        let values = js.record(&[("version", js.number(1.0))])?;
        let mut activated = js.undefined();
        let mut result = js.undefined();
        policy(js, "sessionSnapshotCapture", &Value::Null, |name, input| {
            match name {
                "activations" => {
                    activated = self.hook("sessionActivationSnapshot", std::slice::from_ref(&self.state))?
                }
                "hasActivations" => return Ok(Value::Bool(js.truthy(&js.get(&activated, "length")?))),
                "object" => result = self.snapshot_fields(&values, &activated, input)?,
                _ => return self.snapshot_capture(&values, name),
            }
            Ok(Value::Null)
        })?;
        Ok(result)
    }

    fn snapshot_capture(&self, values: &J::Value, name: &str) -> JsResult<J, Value> {
        let js = self.js;
        match name {
            "captureHistory" => js.set(
                values,
                "history",
                &js.call(&self.input_state()?, "snapshotHistory", &[])?,
            )?,
            "binding" => js.set(
                values,
                "memoryBindingId",
                &js.opt_get(&self.runtime()?, "memoryBindingId")?,
            )?,
            "identity" => {
                js.set(values, "conversationId", &self.get("currentConversationId")?)?;
                js.set(values, "agentId", &js.get(&self.get("definition")?, "id")?)?;
            }
            "captureMemory" => js.set(
                values,
                "memory",
                &js.call(&self.get("currentMemory")?, "snapshot", &[])?,
            )?,
            "hasBinding" => return Ok(Value::Bool(!js.is_undefined(&js.get(values, "memoryBindingId")?))),
            _ => return Err(js.error("Error", "Unknown session snapshot effect")),
        }
        Ok(Value::Null)
    }

    fn snapshot_fields(&self, values: &J::Value, activated: &J::Value, keys: Value) -> JsResult<J> {
        let js = self.js;
        let result = js.object()?;
        for key in keys.as_array().into_iter().flatten().filter_map(Value::as_str) {
            let value = if key == "skills" {
                freeze(js, js.record(&[("activated", activated.clone())])?)?
            } else {
                js.get(values, key)?
            };
            js.set(&result, key, &value)?;
        }
        freeze(js, result)
    }
}
