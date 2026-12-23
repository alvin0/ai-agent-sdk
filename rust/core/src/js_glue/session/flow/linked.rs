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
        let method = match op {
            "store" => "memoryRemember",
            "items" | "snapshot" => "memorySnapshot",
            "forget" => "memoryForget",
            "capture" => "memoryCapture",
            "rewrite" => "memoryRewrite",
            _ => "memoryRender",
        };
        let call = js.get(port, method)?;
        let result = match op {
            "store" | "capture" | "rewrite" => {
                let payload = self.h(op, args)?;
                js.invoke(&call, port, from_ref(&payload))?
            }
            _ => js.invoke(&call, port, args)?,
        };
        match op {
            "forget" | "rewrite" => Ok(result),
            _ => self.h("parseFrozen", &[result]),
        }
    }
}
