use super::{Js, JsResult, Scope, Work};
use crate::execution::policy::{ToolRoundFacts, ToolRoundStop};

impl<J: Js> Work<J> {
    pub(super) async fn dispatch_tools(&self, scope: &Scope<J>, round: J::Value, step: J::Value) -> JsResult<J> {
        let js = self.js;
        let prepared = self.hook("prepareDispatch", &[self.state.clone(), round.clone()])?;
        let scheduled = scope
            .wait_result(self.hook(
                "dispatchRoundTools",
                &[self.state.clone(), prepared.clone(), round.clone(), step.clone()],
            ))
            .await?;
        self.record_dispatch(&round, &prepared, &scheduled)?;
        self.after_batch(scope, &round, &scheduled).await?;
        let event = js.record(&[
            ("type", js.string("step-end")),
            ("turn", self.get("turn")?),
            ("step", step),
            ("trace", js.get(&round, "trace")?),
        ])?;
        scope.wait_result(js.call(&self.state, "emit", &[event])).await?;
        let repeated = self.record_progress(&round, &prepared, &scheduled)?;
        self.finish(scope, (round, prepared, scheduled), repeated).await
    }

    fn record_dispatch(&self, round: &J::Value, prepared: &J::Value, scheduled: &J::Value) -> JsResult<J, ()> {
        let js = self.js;
        self.record_touches(round, scheduled)?;
        let budgeted = self.number(&js.get(scheduled, "budgeted")?);
        self.set("toolCalls", &js.number(self.number(&self.get("toolCalls")?) + budgeted))?;
        let reminders = js.record(&[
            ("toolCalls", self.get("toolCalls")?),
            ("budgetReminders", self.get("budgetReminders")?),
            ("budgetRemindersSent", self.get("budgetRemindersSent")?),
            ("overBudgetNoticesSent", self.get("overBudgetNoticesSent")?),
            ("appendBudgetNotice", self.get("appendBudgetNotice")?),
            ("maxToolCalls", js.get(&self.get("bounds")?, "maxToolCalls")?),
            ("budgetIsAWall", js.get(prepared, "budgetIsAWall")?),
        ])?;
        self.hook("remindToolBudget", std::slice::from_ref(&reminders))?;
        self.set("budgetRemindersSent", &js.get(&reminders, "budgetRemindersSent")?)?;
        self.set("overBudgetNoticesSent", &js.get(&reminders, "overBudgetNoticesSent")?)
    }

    fn record_touches(&self, round: &J::Value, scheduled: &J::Value) -> JsResult<J, ()> {
        let js = self.js;
        if js.is_undefined(&self.get("contextSections")?) {
            return Ok(());
        }
        let results = js.get(scheduled, "results")?;
        let calls = js.get(round, "calls")?;
        if !js.equal(&js.get(&results, "length")?, &js.get(&calls, "length")?) {
            return Ok(());
        }
        let touches = self.get("contextTouches")?;
        for (index, call) in js.elements(&calls)?.into_iter().enumerate() {
            let result = js.get(&results, &index.to_string())?;
            let failed = js.opt_get(&result, "isError")?;
            let touch = js.record(&[
                ("toolName", js.get(&call, "toolName")?),
                ("rawArguments", js.get(&call, "rawArguments")?),
                ("failed", if js.nullish(&failed) { js.boolean(true) } else { failed }),
            ])?;
            js.call(&touches, "push", &[touch])?;
        }
        Ok(())
    }

    async fn after_batch(&self, scope: &Scope<J>, round: &J::Value, scheduled: &J::Value) -> JsResult<J, ()> {
        let js = self.js;
        let callback = js.opt_get(&js.get(&self.get("options")?, "hooks")?, "afterToolBatch")?;
        if js.is_undefined(&callback) {
            return Ok(());
        }
        let results = js.get(scheduled, "results")?;
        if !js.truthy(&js.get(&results, "length")?) {
            return Ok(());
        }
        let calls = js.get(round, "calls")?;
        let map = js.function(move |[result, index, _]| {
            let call = js.call(&js.global_value("Reflect")?, "get", &[calls.clone(), index.clone()])?;
            let name = js.get(&call, "toolName")?;
            let id = js.call(&js.global_value("Reflect")?, "get", &[calls.clone(), index])?;
            js.record(&[
                ("toolName", name),
                ("toolCallId", js.get(&id, "callId")?),
                ("isError", js.get(&result, "isError")?),
            ])
        })?;
        let batch = js.call(&results, "map", &[map])?;
        let run = js.function(move |[context, _, _]| {
            js.invoke(
                &callback,
                &js.undefined(),
                &[batch.clone(), js.get(&context, "signal")?],
            )
        })?;
        let signal = self.get("signal")?;
        let args = js.array(&[js.record(&[("signal", signal.clone())])?])?;
        let guard = js.record(&[("signal", signal), ("name", js.string("afterToolBatch"))])?;
        scope
            .wait_result(self.hook("runOptionalHook", &[run, args, self.get("options")?, guard]))
            .await?;
        Ok(())
    }

    fn record_progress(&self, round: &J::Value, prepared: &J::Value, scheduled: &J::Value) -> JsResult<J> {
        let js = self.js;
        js.call(&self.get("actionSteps")?, "push", &[js.get(prepared, "actionPattern")?])?;
        let progress = js.record(&[
            ("options", self.get("options")?),
            ("bounds", self.get("bounds")?),
            ("consecutiveErrors", self.get("consecutiveErrors")?),
            ("lastRepeat", self.get("lastRepeat")?),
            ("successfulCalls", self.get("successfulCalls")?),
            ("repeatedLimit", js.get(prepared, "repeatedLimitBeforeDispatch")?),
        ])?;
        self.hook(
            "recordToolResults",
            &[
                progress.clone(),
                js.get(round, "calls")?,
                js.get(scheduled, "results")?,
                js.get(prepared, "keys")?,
            ],
        )?;
        self.set("consecutiveErrors", &js.get(&progress, "consecutiveErrors")?)?;
        self.set("lastRepeat", &js.get(&progress, "lastRepeat")?)?;
        self.hook(
            "warnToolCycle",
            &[
                self.get("options")?,
                js.get(prepared, "projectedCycle")?,
                js.get(&self.get("bounds")?, "toolCycleWarningAt")?,
            ],
        )?;
        js.get(&progress, "repeatedLimit")
    }

    fn dispatch_stop(&self, round: &J::Value, scheduled: &J::Value) -> JsResult<J, bool> {
        let js = self.js;
        let facts = ToolRoundFacts {
            concluded: js.truthy(&js.get(scheduled, "concluded")?),
            aborted: self.aborted()?,
            usage_required: js.truthy(&js.get(round, "usageRequired")?),
            usage_unavailable: js.truthy(&js.get(round, "usageUnavailable")?),
        };
        let reason = match facts.decide() {
            ToolRoundStop::None => return Ok(false),
            ToolRoundStop::Concluded => {
                let name = js.get(scheduled, "concludedBy")?;
                let name = if js.nullish(&name) { js.string("unknown") } else { name };
                js.record(&[("kind", js.string("concluded-by-tool")), ("toolName", name)])?
            }
            ToolRoundStop::Aborted => js.record(&[("kind", js.string("aborted"))])?,
            ToolRoundStop::UsageRequired => self.get("usageStop")?,
            ToolRoundStop::UsageUnavailable => self.unavailable_reason(round)?,
        };
        self.set("reason", &reason)?;
        Ok(true)
    }

    fn unavailable_reason(&self, round: &J::Value) -> JsResult<J> {
        let js = self.js;
        let stop = self.hook("accountingUsageStop", &[js.get(&self.get("options")?, "accounting")?])?;
        if !js.nullish(&stop) {
            return Ok(stop);
        }
        let id = js.opt_get(&js.get(round, "report")?, "modelCallId")?;
        let id = if js.nullish(&id) { js.string("unknown") } else { id };
        js.record(&[("kind", js.string("usage-unavailable")), ("modelCallId", id)])
    }

    async fn finish(
        &self,
        scope: &Scope<J>,
        (round, prepared, scheduled): (J::Value, J::Value, J::Value),
        repeated: J::Value,
    ) -> JsResult<J> {
        let js = self.js;
        if self.dispatch_stop(&round, &scheduled)? {
            return Ok(js.boolean(false));
        }
        let input = js.object()?;
        js.spread(&input, self.state.clone())?;
        js.spread(&input, prepared.clone())?;
        for (key, value) in [("round", round), ("scheduled", scheduled), ("repeatedLimit", repeated)] {
            js.set(&input, key, &value)?;
        }
        let assessment = self.hook("assessExhaustion", &[input])?;
        let exhausted = js.get(&assessment, "exhausted")?;
        if js.is_undefined(&exhausted) {
            return Ok(js.boolean(true));
        }
        let tokens = js.equal(&exhausted, &js.string("tokens"));
        let reserve = tokens
            && js.truthy(&js.get(&assessment, "reportReserveReached")?)
            && !js.truthy(&js.get(&prepared, "tokenLimitBeforeDispatch")?);
        let force = (!tokens || reserve)
            && !js.equal(&js.get(&self.get("bounds")?, "onExhausted")?, &js.string("stop"))
            && js.is_undefined(&self.call("admissionStop")?);
        let reason = self.exhausted(scope, exhausted, (reserve, force)).await?;
        self.set("reason", &reason)?;
        Ok(js.boolean(true))
    }
}
