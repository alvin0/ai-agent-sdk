use super::{Js, JsResult, overlay};
use crate::js_glue::{
    callback::bind_callback,
    promise::{Scope, promise},
};

pub(super) fn hooks<J: Js>(js: J, args: J::Value) -> JsResult<J> {
    let host = js.get(&args, "0")?;
    let original = js.get(&args, "1")?;
    let result = overlay(js, original.clone(), &[])?;
    let data = js.record(&[("host", host), ("original", original)])?;
    let before = bind_callback(js, &data, move |[data, context, _]| {
        let lead = Lead { js, data };
        promise(js, |scope| lead.before(scope, context))
    })?;
    let end = bind_callback(js, &data, move |[data, context, _]| {
        let lead = Lead { js, data };
        promise(js, |scope| lead.end(scope, context))
    })?;
    js.set(&result, "beforeStep", &before)?;
    js.set(&result, "onTurnEnd", &end)?;
    Ok(result)
}

struct Lead<J: Js> {
    js: J,
    data: J::Value,
}

impl<J: Js> Lead<J> {
    fn host(&self, name: &str, args: &[J::Value]) -> JsResult<J> {
        self.js.call(&self.js.get(&self.data, "host")?, name, args)
    }

    fn original(&self, name: &'static str, context: J::Value) -> JsResult<J> {
        self.js
            .opt_call(&self.js.get(&self.data, "original")?, name, &[context])
    }

    async fn before(self, scope: Scope<J>, context: J::Value) -> JsResult<J> {
        let js = self.js;
        scope.wait_result(self.host("flushReports", &[])).await?;
        let decision = scope.wait_result(self.original("beforeStep", context)).await?;
        if js.nullish(&decision) {
            js.record(&[("kind", js.string("proceed"))])
        } else {
            Ok(decision)
        }
    }

    async fn end(self, scope: Scope<J>, context: J::Value) -> JsResult<J> {
        let js = self.js;
        let decision = scope.wait_result(self.original("onTurnEnd", context.clone())).await?;
        if js.equal(&js.opt_get(&decision, "kind")?, &js.string("yield")) {
            self.host("deferReports", &[])?;
            self.host("yielded", &[js.string("host")])?;
            return Ok(decision);
        }
        if self.continues(&decision, &context)? {
            return Ok(decision);
        }
        self.finish(&scope, js.get(&context, "canContinue")?).await
    }

    fn continues(&self, decision: &J::Value, context: &J::Value) -> JsResult<J, bool> {
        let js = self.js;
        if !js.equal(&js.opt_get(decision, "kind")?, &js.string("continue"))
            || !js.truthy(&js.get(context, "canContinue")?)
        {
            return Ok(false);
        }
        if !js.is_array(&js.get(decision, "messages")?)? {
            return Ok(true);
        }
        Ok(js
            .numeric(&js.get(&js.get(decision, "messages")?, "length")?)
            .unwrap_or_default()
            > 0.0)
    }

    async fn finish(&self, scope: &Scope<J>, can_continue: J::Value) -> JsResult<J> {
        let js = self.js;
        let host = js.get(&self.data, "host")?;
        scope
            .wait_result(js.opt_call(&host, "onLeadEnd", std::slice::from_ref(&can_continue)))
            .await?;
        if !js.truthy(&can_continue) {
            self.host("deferReports", &[])?;
            if js.truthy(&self.host("shouldYield", &[])?) {
                return self.yield_for("capacity");
            }
            return Ok(js.undefined());
        }
        let delivered = scope.wait_result(self.host("flushReports", &[])).await?;
        if !js.truthy(&delivered) && js.truthy(&self.host("shouldYield", &[])?) {
            self.host("deferReports", &[])?;
            return self.yield_for("workers");
        }
        Ok(js.undefined())
    }

    fn yield_for(&self, reason: &str) -> JsResult<J> {
        self.host("yielded", &[self.js.string(reason)])?;
        self.js.record(&[("kind", self.js.string("yield"))])
    }
}
