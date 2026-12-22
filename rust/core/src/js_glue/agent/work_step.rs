mod dispatch_tools;

use super::{Js, JsResult};
use crate::{
    execution::policy,
    js_glue::promise::{Scope, promise},
};

pub(super) fn dispatch<J: Js>(js: J, args: &J::Value, hooks: J::Value) -> JsResult<J> {
    let state = js.get(args, "1")?;
    let work = Work { js, state, hooks };
    let operation = js.text(&js.get(args, "0")?).unwrap_or_default();
    if operation == "canStart" {
        return work.can_start();
    }
    let round = js.get(args, "2")?;
    let step = js.get(args, "3")?;
    promise(js, move |scope| async move {
        match operation.as_str() {
            "prepare" => work.prepare(&scope).await,
            "request" => work.request(&scope).await,
            "dispatch" => work.dispatch_tools(&scope, round, step).await,
            _ => Err(js.error("TypeError", "Unknown turn work operation")),
        }
    })
}

struct Work<J: Js> {
    js: J,
    state: J::Value,
    hooks: J::Value,
}

impl<J: Js> Work<J> {
    fn get(&self, key: &str) -> JsResult<J> {
        self.js.get(&self.state, key)
    }

    fn set(&self, key: &str, value: &J::Value) -> JsResult<J, ()> {
        self.js.set(&self.state, key, value)
    }

    fn hook(&self, key: &str, args: &[J::Value]) -> JsResult<J> {
        self.js.call(&self.hooks, key, args)
    }

    fn call(&self, key: &str) -> JsResult<J> {
        self.js.call(&self.state, key, &[])
    }

    fn number(&self, value: &J::Value) -> f64 {
        self.js.numeric(value).unwrap_or(f64::NAN)
    }

    fn limit(&self) -> JsResult<J> {
        let until = self.get("finalizeUntil")?;
        if self.js.nullish(&until) {
            self.get("maxSteps")
        } else {
            Ok(until)
        }
    }

    fn aborted(&self) -> JsResult<J, bool> {
        Ok(self.js.truthy(&self.js.get(&self.get("signal")?, "aborted")?))
    }

    fn can_start(&self) -> JsResult<J> {
        let js = self.js;
        let allowed = js.is_undefined(&self.get("reason")?);
        let steps = self.number(&self.call("workSteps")?);
        let limit = self.number(&self.limit()?);
        Ok(js.boolean(policy::turn_steps_available(allowed, steps, limit, self.aborted()?)))
    }

    async fn prepare(&self, scope: &Scope<J>) -> JsResult<J> {
        let js = self.js;
        self.set("reason", &self.call("admissionStop")?)?;
        if !js.is_undefined(&self.get("reason")?) {
            return Ok(js.boolean(false));
        }
        if self.number(&self.get("steps")?) > 0.0
            && js.is_undefined(&self.get("finalizeUntil")?)
            && self.number(&self.call("timeSpent")?) >= self.number(&self.get("maxTurnDurationMs")?)
        {
            let reason = self
                .exhausted(
                    scope,
                    js.string("time"),
                    (
                        false,
                        !js.equal(&js.get(&self.get("bounds")?, "onExhausted")?, &js.string("stop")),
                    ),
                )
                .await?;
            self.set("reason", &reason)?;
            return Ok(js.boolean(false));
        }
        self.hook("remindTurnBudgets", std::slice::from_ref(&self.state))?;
        let sections = self.get("contextSections")?;
        if !js.is_undefined(&sections) {
            scope
                .wait_result(js.call(
                    &sections,
                    "reconcile",
                    &[self.get("steps")?, self.get("contextTouches")?, self.get("signal")?],
                ))
                .await?;
            self.set("contextTouches", &js.array(&[])?)?;
        }
        Ok(js.boolean(true))
    }

    async fn request(&self, scope: &Scope<J>) -> JsResult<J> {
        let js = self.js;
        let step = js.number(self.number(&self.get("steps")?) + 1.0);
        let options = self.get("options")?;
        let dedicated = self.get("dedicatedFinalOutput")?;
        let final_context = self.get("finalContext")?;
        let work_steps = self.get("workSteps")?;
        let input = js.record(&[
            ("options", options.clone()),
            ("signal", self.get("signal")?),
            ("emit", self.get("emit")?),
            ("emitMaintenance", self.get("emitMaintenance")?),
            ("root", self.get("root")?),
            ("turn", self.get("turn")?),
            ("step", step.clone()),
            ("phase", self.hook("roundPhase", &[options, dedicated.clone()])?),
            ("position", self.call("position")?),
        ])?;
        let round = scope
            .wait_result(self.hook("requestModelRound", &[self.state.clone(), input]))
            .await?;
        self.set("steps", &js.number(self.number(&self.get("steps")?) + 1.0))?;
        if !js.is_undefined(&js.get(&round, "report")?) {
            js.call(&self.get("modelCallReports")?, "push", &[js.get(&round, "report")?])?;
        }
        let usage_stop = self.hook("roundUsageStop", &[self.get("options")?, round.clone()])?;
        self.set("usageStop", &usage_stop)?;
        let context = js.record(&[
            ("finalContext", final_context),
            ("workSteps", work_steps),
            ("dedicatedFinalOutput", dedicated),
            ("usageStop", self.get("usageStop")?),
            ("limit", self.limit()?),
        ])?;
        let decision = scope
            .wait_result(self.hook("processModelRound", &[context, round.clone(), step.clone()]))
            .await?;
        js.record(&[("step", step), ("round", round), ("decision", decision)])
    }

    async fn exhausted(&self, scope: &Scope<J>, budget: J::Value, (reserve, force): (bool, bool)) -> JsResult<J> {
        let js = self.js;
        if force {
            return scope
                .wait_result(self.hook("forceAnswer", &[self.get("finalContext")?, budget, js.boolean(reserve)]))
                .await;
        }
        let result = js.record(&[
            ("kind", js.string("budget-exhausted")),
            ("budget", budget),
            ("forcedFinalAnswer", js.boolean(false)),
        ])?;
        if reserve {
            js.define(&result, "trigger", &js.string("report-reserve"))?;
        }
        Ok(result)
    }
}
