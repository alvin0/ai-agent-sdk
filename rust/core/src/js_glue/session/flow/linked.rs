//! Select the live or detached memory exactly once per operation. In particular
//! a null result from a detached store cannot fall through to the closed port.
use super::{Flow, Js, JsResult};
use std::slice::from_ref;
impl<J: Js> Flow<J> {
    pub(super) fn linked_memory(&self, state: J::Value) -> JsResult<J> {
        self.h("records", &[self.bind(&state, Self::access_memory)?])
    }
    fn access_memory(&self, state: &J::Value, args: &[J::Value]) -> JsResult<J> {
        let js = self.js;
        let [key, tail @ ..] = args else {
            return Err(js.error("TypeError", "Missing memory operation"));
        };
        let op = js.text(key).unwrap_or_default();
        let closed = js.invoke(&js.get_static(state, "closed")?, &js.undefined(), &[])?;
        let linked = js.is_undefined(&closed);
        let port = if linked { js.get_static(state, "port")? } else { closed };
        let args = if op == "items" { &[][..] } else { tail };
        let value = if linked {
            self.memory_port(&port, &op, args)?
        } else {
            let method = match op.as_str() {
                "items" => "snapshot",
                "store" => "remember",
                "capture" => "captureOriginalObjective",
                "rewrite" => "rewriteCapturedObjective",
                other => other,
            };
            js.call(&port, method, args)?
        };
        match op.as_str() {
            "items" => {
                let pair = js.array(&[js.get_static(&value, "items")?, js.get_static(state, "published")?])?;
                let items = crate::js_glue::session_memory::published(js, &pair)?;
                self.h("republish", &[state.clone(), items])
            }
            "forget" if js.truthy(&value) => {
                js.call_static(&js.get_static(state, "published")?, "delete", args)?;
                Ok(value)
            }
            "store" | "capture" if !js.nullish(&value) => {
                js.call_static(
                    &js.get_static(state, "published")?,
                    "set",
                    &[js.get_static(&value, "id")?, value.clone()],
                )?;
                Ok(value)
            }
            "rewrite" | "capture" => Ok(js.undefined()),
            _ => Ok(value),
        }
    }
    fn memory_port(&self, port: &J::Value, op: &str, args: &[J::Value]) -> JsResult<J> {
        let js = self.js;
        // A write sends the packet that the host makes from its arguments.
        let (method, packet) = match op {
            "store" => ("memoryRemember", Some("store")),
            "items" | "snapshot" => ("memorySnapshot", None),
            "forget" => ("memoryForget", None),
            "capture" => ("memoryCapture", Some("capture")),
            "rewrite" => ("memoryRewrite", Some("rewrite")),
            _ => ("memoryRender", None),
        };
        let call = js.get_static(port, method)?;
        let result = if op == "store" {
            let source = args.first().cloned().unwrap_or_else(|| js.undefined());
            let seed = crate::js_glue::memory_host::capture_seed(js, &source)?;
            js.invoke(&call, port, from_ref(&self.h("store", &[seed])?))?
        } else if let Some(packet) = packet {
            js.invoke(&call, port, from_ref(&self.h(packet, args)?))?
        } else if method == "memoryRender" {
            let max = args.first().cloned().unwrap_or_else(|| js.undefined());
            js.invoke(&call, port, &[crate::js_glue::session_memory::render_limit(js, max)?])?
        } else {
            js.invoke(&call, port, args)?
        };
        match op {
            "forget" | "rewrite" => Ok(result),
            _ => self.h("parseFrozen", &[result]),
        }
    }
}
