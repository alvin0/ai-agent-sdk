use super::{Owner, freeze};
use crate::js_glue::{
    Js, JsResult,
    callback::bind_callback,
    promise::{Deferred, Scope, promise},
};

impl<J: Js> Owner<J> {
    pub(super) fn close(&self, input: J::Value) -> JsResult<J> {
        let js = self.js;
        let closing = self.get("closing")?;
        if !js.is_undefined(&closing) {
            return Ok(closing);
        }
        let signal = self.hook("captureCloseSignal", &[input])?;
        let deferred = Deferred::new(js)?;
        self.set("closing", deferred.promise.clone())?;
        let result = (|| {
            let options = js.record(&[("timeoutMs", self.get("closeTimeoutMs")?)])?;
            if !js.is_undefined(&signal) {
                js.define(&options, "signal", &signal)?;
            }
            let quiescence = self.call("operations", "beginClose", &[options])?;
            self.call("observation", "stopAdmission", &[])?;
            let ctx = js.record(&[("owner", self.state.clone()), ("quiescence", quiescence)])?;
            let closing = promise(js, |scope| async move { Closing { js, ctx }.finish(&scope).await })?;
            js.call(&closing, "then", &[deferred.resolve, deferred.reject])?;
            Ok(deferred.promise)
        })();
        if result.is_err() {
            self.set("closing", js.undefined())?;
        }
        result
    }
}

struct Closing<J: Js> {
    js: J,
    ctx: J::Value,
}

impl<J: Js> Closing<J> {
    fn get(&self, key: &str) -> JsResult<J> {
        self.js.get(&self.ctx, key)
    }
    fn set(&self, key: &str, value: &J::Value) -> JsResult<J, ()> {
        self.js.set(&self.ctx, key, value)
    }
    fn owner(&self) -> JsResult<J, Owner<J>> {
        Ok(Owner {
            js: self.js,
            state: self.get("owner")?,
        })
    }

    async fn finish(&self, scope: &Scope<J>) -> JsResult<J> {
        let js = self.js;
        let owner = self.owner()?;
        let effects = js.object()?;
        for name in [
            "quiescence",
            "disposeEmbeddings",
            "closingComponents",
            "closeTeam",
            "closeSessions",
            "closeClock",
            "providerTimedOut",
            "closeProvider",
            "observationDeadline",
            "flushObservation",
            "sealObservation",
            "closeExporters",
            "finishClose",
        ] {
            let effect = bind_callback(js, &self.ctx, move |[ctx, index, _]| {
                Self { js, ctx }.effect(name, index)
            })?;
            js.set(&effects, name, &effect)?;
        }
        scope
            .wait_result(owner.hook("compositionSteps", &[js.string("runtimeClose"), effects]))
            .await?;
        let quiescence = scope.wait_result(self.get("quiescence")).await?;
        let result = js.record(&[("state", js.string("closed"))])?;
        js.spread(&result, quiescence)?;
        js.define(&result, "components", &freeze(js, self.get("components")?)?)?;
        js.define(&result, "observationHealth", &owner.call("observation", "health", &[])?)?;
        freeze(js, result)
    }

    fn effect(&self, name: &'static str, index: J::Value) -> JsResult<J> {
        let js = self.js;
        let owner = self.owner()?;
        match name {
            "quiescence" => js.call(
                &self.get("quiescence")?,
                "then",
                &[js.function(move |_| Ok(js.null()))?],
            ),
            "disposeEmbeddings" => {
                owner.call("embeddings", "dispose", &[])?;
                owner.call("catalogs", "dispose", &[])
            }
            "closingComponents" => self.components(&owner),
            "closeTeam" | "flushObservation" | "closeExporters" => {
                let ctx = self.ctx.clone();
                promise(js, move |scope| async move {
                    Self { js, ctx }.close_async(name, index, &scope).await
                })
            }
            "closeSessions" => self.close_sessions(&owner),
            "closeClock" => js.array(&[owner.call("platform", "monotonicNow", &[])?, self.get("deadline")?]),
            "providerTimedOut" => self.timed_out_provider(&index),
            "closeProvider" => self.close_provider(&owner, &index),
            "observationDeadline" => {
                let deadline = owner.call("observation", "observationDeadline", &[self.get("deadline")?])?;
                self.set("observationDeadline", &deadline)?;
                Ok(js.undefined())
            }
            "sealObservation" => owner.call("observation", "seal", &[]),
            _ => owner.call("operations", "finishClose", &[]),
        }
    }

    fn components(&self, owner: &Owner<J>) -> JsResult<J> {
        let js = self.js;
        self.set("deadline", &owner.call("operations", "closeDeadlineAt", &[])?)?;
        for (target, source) in [("teams", "teams"), ("components", "closedTeams")] {
            let copied = js.call(&js.global_value("Array")?, "from", &[owner.get(source)?])?;
            self.set(target, &copied)?;
        }
        js.record(&[
            ("teams", js.get(&self.get("teams")?, "length")?),
            ("sessions", js.get(&owner.get("sessionLifecycles")?, "size")?),
            ("providers", js.get(&owner.get("providersOwned")?, "length")?),
        ])
    }

    async fn close_async(&self, name: &str, index: J::Value, scope: &Scope<J>) -> JsResult<J> {
        let js = self.js;
        let owner = self.owner()?;
        match name {
            "closeTeam" => {
                let team = self.indexed(&self.get("teams")?, &index)?;
                let pending = js.call(&team, "closeForRuntime", &[self.get("deadline")?])?;
                let report = scope.wait_result(Ok(pending)).await?;
                self.push(report)?;
            }
            "flushObservation" => {
                let pending = owner.call("observation", "flushUntil", &[self.get("observationDeadline")?])?;
                scope.wait_result(Ok(pending)).await?;
            }
            _ => {
                let pending = owner.call("exporters", "close", &[self.get("observationDeadline")?])?;
                let closed = scope.wait_result(Ok(pending)).await?;
                for report in js.elements(&closed)? {
                    self.push(report)?;
                }
            }
        }
        Ok(js.undefined())
    }

    fn close_sessions(&self, owner: &Owner<J>) -> JsResult<J> {
        let js = self.js;
        let sessions = owner.call("sessionLifecycles", "close", &[])?;
        let work = bind_callback(js, &sessions, |[sessions, _, _]| Ok(sessions))?;
        let closing = owner.hook("atDeadline", &[owner.get("resources")?, self.get("deadline")?, work])?;
        js.call(&closing, "catch", &[js.function(move |_| Ok(js.undefined()))?])
    }

    fn close_provider(&self, owner: &Owner<J>, index: &J::Value) -> JsResult<J> {
        let js = self.js;
        let provider = self.indexed(&owner.get("providersOwned")?, index)?;
        let now = bind_callback(js, &owner.get("platform")?, move |[platform, _, _]| {
            js.call(&platform, "monotonicNow", &[])
        })?;
        let deadline = js.record(&[("at", self.get("deadline")?), ("now", now)])?;
        self.push(js.call(&provider, "close", &[deadline])?)
    }

    fn timed_out_provider(&self, index: &J::Value) -> JsResult<J> {
        let js = self.js;
        let id = js.call(&js.string("provider-"), "concat", std::slice::from_ref(index))?;
        let error = freeze(
            js,
            js.record(&[
                ("code", js.string("CAPABILITY_CLEANUP_TIMEOUT")),
                ("stage", js.string("provider-cleanup")),
                (
                    "message",
                    js.string("Provider cleanup did not start before the runtime close deadline"),
                ),
            ])?,
        )?;
        self.push(freeze(
            js,
            js.record(&[
                ("kind", js.string("provider-registration")),
                ("id", id),
                ("status", js.string("timed-out")),
                ("error", error),
            ])?,
        )?)
    }

    fn push(&self, report: J::Value) -> JsResult<J> {
        self.js.call(&self.get("components")?, "push", &[report])?;
        Ok(self.js.undefined())
    }

    fn indexed(&self, values: &J::Value, index: &J::Value) -> JsResult<J> {
        let key = self.js.global_call("String", std::slice::from_ref(index))?;
        self.js.get(values, &self.js.text(&key).unwrap_or_default())
    }
}
