use super::{Effect, EffectPayload, Operation, Running, effects::Reply};
use crate::js_glue::{
    Js, JsResult, Type,
    host_effects::{body, exchange},
    promise::Scope,
};

impl<J: Js> Running<J> {
    pub(super) async fn fetch(
        &self,
        scope: &Scope<J>,
        op: &Operation<J>,
        signal: &J::Value,
    ) -> JsResult<J, Reply<J::Value>> {
        let js = self.js;
        let has_body = op.has_body(js)?;
        let body = if has_body { self.request_body(op.id)? } else { js.null() };
        if has_body && js.type_of(&body) == Type::Null {
            return Err(js.error("Error", "Rust did not provide the declared HTTP request body"));
        }
        if let Some((options, redirect)) = &self.http {
            let result = if let (Some(port), EffectPayload::Owned(Effect::Fetch { method, url, .. }, _)) =
                (&self.provider, &op.payload)
            {
                port.exchange(scope, (method, url), (body, signal, redirect)).await
            } else {
                exchange(js, scope, (options, redirect), (op.request(js, body)?, signal)).await
            };
            if self.provider.is_none() {
                self.ready.checkpoint(scope).await?;
            }
            let (status, headers, body) = result?;
            let present = body.is_some();
            match body {
                Some(reader) if self.aborted(signal)? => {
                    body::cancel(js, &reader, js.get(signal, "reason")?)?;
                }
                Some(reader) => {
                    self.bodies.borrow_mut().insert(op.id, body::Body::Stream(reader));
                }
                None => {}
            }
            if self.provider.is_some()
                && let Some(n) = js.numeric(&status)
                && n.fract() == 0.
                && (0.0..=65535.0).contains(&n)
            {
                return Ok(Reply::Head(self.effect_id(&status)?, present, headers));
            }
            return js
                .record(&[("status", status), ("headers", headers), ("body", js.boolean(present))])
                .map(Reply::Value);
        }
        let request = op.request(js, body)?;
        let response = scope
            .wait_result(js.call(&self.host, "fetch", &[request, signal.clone()]))
            .await?;
        let status = js.get(&response, "status")?;
        let headers = js.get(&response, "headers")?;
        let body = js.get(&response, "body")?;
        let present = js.type_of(&body) != Type::Null;
        if self.aborted(signal)? {
            js.opt_call(&body, "cancel", &[js.get(signal, "reason")?])?;
        } else if js.truthy(&body) {
            self.bodies.borrow_mut().insert(op.id, body::Body::Host(body));
        }
        js.record(&[("status", status), ("headers", headers), ("body", js.boolean(present))])
            .map(Reply::Value)
    }
}
