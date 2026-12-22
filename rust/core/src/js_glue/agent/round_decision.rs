use super::{Js, JsResult, overlay};
use crate::{
    execution::policy::RoundDecision,
    js_glue::{
        callback::bind_callback,
        promise::{Scope, promise},
    },
};

pub(super) fn dispatch<J: Js>(js: J, args: &J::Value, hooks: J::Value) -> JsResult<J> {
    let ctx = js.get(args, "0")?;
    let round = js.get(args, "1")?;
    let step = js.get(args, "2")?;
    promise(js, move |scope| async move {
        let final_context = js.get(&ctx, "finalContext")?;
        let data = js.record(&[
            ("ctx", ctx),
            ("round", round),
            ("step", step),
            ("hooks", hooks),
            ("final", final_context),
        ])?;
        Round { js, data }.run(&scope).await
    })
}

struct Round<J: Js> {
    js: J,
    data: J::Value,
}

impl<J: Js> Round<J> {
    fn get(&self, key: &str) -> JsResult<J> {
        self.js.get(&self.data, key)
    }

    fn hook(&self, name: &str, args: &[J::Value]) -> JsResult<J> {
        self.js.call(&self.get("hooks")?, name, args)
    }

    fn commit(&self) -> JsResult<J> {
        let js = self.js;
        bind_callback(js, &self.data, move |[data, _, _]| {
            promise(js, move |scope| async move {
                let state = Self { js, data };
                let final_context = state.get("final")?;
                let text = scope
                    .wait_result(state.hook("commitModelRound", &[final_context.clone(), state.get("round")?]))
                    .await?;
                js.set(&final_context, "text", &text)?;
                Ok(js.undefined())
            })
        })
    }

    async fn run(&self, scope: &Scope<J>) -> JsResult<J> {
        let js = self.js;
        let commit = self.commit()?;
        js.set(&self.data, "commitRound", &commit)?;
        let callbacks = js.record(&[("commit", commit)])?;
        for key in ["failed", "facts", "retry", "warn", "finalize"] {
            let f = bind_callback(js, &self.data, move |[data, _, _]| Self { js, data }.effect(key))?;
            js.define(&callbacks, key, &f)?;
        }
        let action = scope
            .wait_result(self.hook("agentTask", &[js.string("turnRoundDecision"), js.null(), callbacks]))
            .await?;
        self.project(action)
    }

    fn effect(self, key: &'static str) -> JsResult<J> {
        let js = self.js;
        let round = self.get("round")?;
        let final_context = self.get("final")?;
        match key {
            "failed" => Ok(js.boolean(js.equal(&js.get(&js.get(&round, "finish")?, "kind")?, &js.string("error")))),
            "facts" => self.facts(&round, &final_context),
            "warn" => self.hook(
                "warnDuplicateToolIds",
                &[
                    js.get(&final_context, "options")?,
                    js.get(&round, "droppedDuplicateCalls")?,
                ],
            ),
            _ => promise(js, move |scope| self.stop_or_retry(scope, key, (round, final_context))),
        }
    }

    async fn stop_or_retry(
        self,
        scope: Scope<J>,
        key: &str,
        (round, final_context): (J::Value, J::Value),
    ) -> JsResult<J> {
        let js = self.js;
        let reason = if key == "retry" {
            let ctx = overlay(js, self.get("ctx")?, &[("commitRound", self.get("commitRound")?)])?;
            let result = scope
                .wait_result(self.hook("retryErroredRound", &[ctx, round, self.get("step")?]))
                .await?;
            if js.equal(&result, &js.string("retry")) {
                return Ok(result);
            }
            result
        } else {
            let admission = js.call(&final_context, "admissionStop", &[])?;
            if js.nullish(&admission) {
                scope
                    .wait_result(self.hook("finalizeStructuredOutput", &[final_context]))
                    .await?
            } else {
                admission
            }
        };
        js.set(&self.data, "reason", &reason)?;
        Ok(js.string("stop"))
    }

    fn facts(&self, round: &J::Value, final_context: &J::Value) -> JsResult<J> {
        let js = self.js;
        let ctx = self.get("ctx")?;
        js.record(&[
            ("finish", js.get(&js.get(round, "finish")?, "kind")?),
            ("aborted", js.get(&js.get(final_context, "signal")?, "aborted")?),
            ("usageRequired", js.boolean(js.truthy(&js.get(round, "usageRequired")?))),
            (
                "hasUsageStop",
                js.boolean(!js.is_undefined(&js.get(&ctx, "usageStop")?)),
            ),
            (
                "hasCalls",
                js.boolean(!js.equal(&js.get(&js.get(round, "calls")?, "length")?, &js.number(0.0))),
            ),
            (
                "hasTools",
                js.boolean(!js.is_undefined(&js.get(&js.get(final_context, "options")?, "tools")?)),
            ),
            (
                "usageUnavailable",
                js.boolean(js.truthy(&js.get(round, "usageUnavailable")?)),
            ),
            ("dedicatedFinal", js.get(&ctx, "dedicatedFinalOutput")?),
        ])
    }

    fn project(&self, action: J::Value) -> JsResult<J> {
        let js = self.js;
        if js.equal(&action, &js.string("retry")) {
            return js.record(&[("kind", js.string("retry"))]);
        }
        let code = js.numeric(&action).unwrap_or(-1.0);
        if code == f64::from(RoundDecision::Dispatch as u8) {
            return js.record(&[("kind", js.string("dispatch"))]);
        }
        let reason = self.reason(code)?;
        js.record(&[("kind", js.string("stop")), ("reason", reason)])
    }

    fn reason(&self, code: f64) -> JsResult<J> {
        let js = self.js;
        let round = self.get("round")?;
        if code == f64::from(RoundDecision::Error as u8) {
            return js.record(&[
                ("kind", js.string("error")),
                ("failure", js.get(&js.get(&round, "finish")?, "failure")?),
            ]);
        }
        if code == f64::from(RoundDecision::UsageRequired as u8) {
            return js.get(&self.get("ctx")?, "usageStop");
        }
        if code == f64::from(RoundDecision::UsageUnavailable as u8) {
            return self.unavailable(&round);
        }
        let kind = if code == f64::from(RoundDecision::Aborted as u8) {
            "aborted"
        } else if code == f64::from(RoundDecision::MaxTokens as u8) {
            "max-tokens"
        } else if code == f64::from(RoundDecision::Completed as u8) {
            "completed"
        } else {
            return self.get("reason");
        };
        js.record(&[("kind", js.string(kind))])
    }

    fn unavailable(&self, round: &J::Value) -> JsResult<J> {
        let js = self.js;
        let options = js.get(&self.get("final")?, "options")?;
        let stop = self.hook("accountingUsageStop", &[js.get(&options, "accounting")?])?;
        if !js.nullish(&stop) {
            return Ok(stop);
        }
        let id = js.opt_get(&js.get(round, "report")?, "modelCallId")?;
        js.record(&[
            ("kind", js.string("usage-unavailable")),
            ("modelCallId", if js.nullish(&id) { js.string("unknown") } else { id }),
        ])
    }
}
