use super::State;
use crate::js_glue::{
    Js, JsResult,
    promise::{Scope, promise},
    settlement,
};
use serde_json::{Value, json};

impl<J: Js> State<J> {
    pub(super) fn reset(&self, member: J::Value) -> JsResult<J> {
        let js = self.js;
        self.chunks.borrow_mut().clear();
        if self.failures.borrow().is_empty() {
            self.next_id.set(0);
        }
        self.thrown.take();
        js.call_static(&self.block_ids, "clear", &[])?;
        let member = if js.nullish(&member) { js.undefined() } else { member };
        let source = js.call_static(&self.adapter, "open", &[member])?;
        let symbol = js.iterator_key(true)?;
        let method = js.call_static(&js.global_value("Reflect")?, "get", &[source.clone(), symbol])?;
        self.source.replace(Some(js.invoke(&method, &source, &[])?));
        Ok(js.undefined())
    }

    pub(super) async fn pull(&self, scope: &Scope<J>) -> JsResult<J, Option<J::Value>> {
        let js = self.js;
        let source = self.source.borrow().clone();
        let Some(source) = source else {
            return Ok(None);
        };
        let item = scope.wait_result(js.call_static(&source, "next", &[])).await?;
        self.unpack(item)
    }

    fn unpack(&self, item: J::Value) -> JsResult<J, Option<J::Value>> {
        let js = self.js;
        if js.equal(&js.get_static(&item, "done")?, &js.boolean(true)) {
            self.source.take();
            Ok(None)
        } else {
            Ok(Some(js.get_static(&item, "value")?))
        }
    }

    pub(super) async fn read(&self, scope: &Scope<J>, inspect: bool) -> JsResult<J, Value> {
        let js = self.js;
        // While deciding an attempt the progress reader owns next(), including
        // its rejection. Once forwarding, pull() belongs directly to the caller.
        let source = self.source.borrow().clone();
        let Some(source) = source else {
            return Ok(json!({"kind":"end"}));
        };
        let progress = promise(js, |reader| async move {
            reader.wait_result(js.call_static(&source, "next", &[])).await
        });
        let Some(chunk) = self.unpack(scope.wait_result(progress).await?)? else {
            return Ok(json!({"kind":"end"}));
        };
        let id = self.allocate()?;
        self.chunks.borrow_mut().insert(id, chunk.clone());
        if js.equal(&js.get_static(&chunk, "type")?, &js.string("usage-progress")) {
            return Ok(json!({"kind":"progress","id":id}));
        }
        if js.equal(&js.get_static(&chunk, "type")?, &js.string("finish")) {
            let reason = js.get_static(&chunk, "reason")?;
            if js.equal(&js.get_static(&reason, "kind")?, &js.string("error")) {
                return Ok(json!({"kind":"error","id":id}));
            }
        }
        let prefix = if inspect { self.prefix(&chunk)? } else { Value::Null };
        Ok(json!({"kind":"chunk","id":id,"prefix":prefix}))
    }

    fn prefix(&self, chunk: &J::Value) -> JsResult<J, Value> {
        let js = self.js;
        let is_type = |kind| -> JsResult<J, bool> { Ok(js.equal(&js.get_static(chunk, "type")?, &js.string(kind))) };
        let delta = is_type("reasoning-delta")?;
        let start =
            !delta && is_type("block-start")? && js.equal(&js.get_static(chunk, "blockType")?, &js.string("reasoning"));
        let end = !delta && !start && is_type("block-end")?;
        let ends_reasoning = end
            && js.equal(
                &js.get_static(&js.get_static(chunk, "block")?, "type")?,
                &js.string("reasoning"),
            );
        let block = if start || (end && !ends_reasoning) {
            self.intern(js.get_static(chunk, "index")?)?
        } else {
            js.number(0.0)
        };
        Ok(json!({"delta":delta,"start":start,"end":end,"endsReasoning":ends_reasoning,"block":self.id(&block)?}))
    }

    fn intern(&self, index: J::Value) -> JsResult<J> {
        let js = self.js;
        let previous = js.call_static(&self.block_ids, "get", std::slice::from_ref(&index))?;
        if !js.is_undefined(&previous) {
            return Ok(previous);
        }
        let size = js.get_static(&self.block_ids, "size")?;
        let id = js.number(js.numeric(&size).unwrap_or_default() + 1.0);
        js.call_static(&self.block_ids, "set", &[index, id.clone()])?;
        Ok(id)
    }

    pub(super) async fn close(&self, scope: &Scope<J>) -> JsResult<J, ()> {
        let js = self.js;
        let iterator = self.source.take();
        let Some(iterator) = iterator else {
            return Ok(());
        };
        let adapter = self.adapter.clone();
        let hooks = self.hooks.clone();
        let close = promise(js, |closing| async move {
            let returned = js.opt_call(&iterator, "return", &[])?;
            if js.is_undefined(&returned) {
                return Ok(js.undefined());
            }
            let timeout = js.get_static(&adapter, "teardownTimeoutMs")?;
            let timeout = if js.nullish(&timeout) {
                30_000.0
            } else {
                js.numeric(&timeout).unwrap_or(f64::NAN)
            };
            let delay = crate::leaf::settlement::delay(timeout).map_err(|_| {
                js.error(
                    "RangeError",
                    "withRetry teardownTimeoutMs must be a positive finite number",
                )
            });
            let returned = js.call_static(&js.global_value("Promise")?, "resolve", &[returned])?;
            let settled = closing.wait_result(settlement::bounded(js, returned, delay)).await?;
            if js.truthy(&settled) {
                return Ok(js.undefined());
            }
            let message = js.call_static(
                &js.string("retry attempt teardown exceeded "),
                "concat",
                &[js.number(timeout), js.string("ms")],
            )?;
            let constructor = js.get_static(&hooks, "ModelError")?;
            Err(js.throw(js.construct(&constructor, &[message, js.string("MODEL_TEARDOWN_TIMEOUT")])?))
        });
        scope.wait_result(close).await.map(drop)
    }
}
