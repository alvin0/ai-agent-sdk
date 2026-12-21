use super::{Js, JsResult, Ledger, Value, callback_with, freeze, from_host, json, to_host};

impl<J: Js> Ledger<J> {
    pub(super) fn record_model(&self, report: &J::Value, request: J::Value) -> JsResult<J> {
        let js = self.js;
        let mut duplicate = js.undefined();
        let mut id = js.undefined();
        let budget = !js.equal(&self.get("budget")?, &js.boolean(false));
        let input = json!({"policy": from_host(js, self.field("usagePolicy", "onMissing")?)?, "budget": budget});
        let plan = self.run("ledgerModel", input, |step, _| {
            let value = match step {
                "id" => {
                    id = js.get(report, "modelCallId")?;
                    id.clone()
                }
                "duplicate" => self.call("modelCalls", "has", std::slice::from_ref(&id))?,
                "stopDuplicate" => {
                    duplicate = self.duplicate_model(report, &id)?;
                    return Ok(Value::Null);
                }
                "model" => js.array(&[
                    self.field("modelCalls", "size")?,
                    self.field("limits", "maxModelCalls")?,
                ])?,
                "attempt" => js.array(&[
                    js.get(&js.get(report, "attempts")?, "length")?,
                    self.field("limits", "maxAttemptsPerCall")?,
                ])?,
                "reserve" => self.reserve_model(report)?,
                _ => js.get(report, "coverage")?,
            };
            from_host(js, value)
        })?;
        if plan.is_null() {
            return Ok(duplicate);
        }
        self.apply_usage(report, request, &plan)
    }

    fn duplicate_model(&self, report: &J::Value, id: &J::Value) -> JsResult<J> {
        let stored = self.call("modelCalls", "get", std::slice::from_ref(id))?;
        let report = self.fallback(stored, || Ok(report.clone()))?;
        let flags = json!({"usageRequired": true, "usageUnavailable": false});
        let decision = freeze(self.js, self.usage_decision(report, &flags)?)?;
        self.latch(&decision)?;
        Ok(decision)
    }

    fn reserve_model(&self, report: &J::Value) -> JsResult<J> {
        let js = self.js;
        self.charge(report.clone())?;
        self.call("modelCalls", "set", &[js.get(report, "modelCallId")?, report.clone()])?;
        self.hook("mergeDelivery", &[self.get("tracker")?, js.get(report, "delivery")?])?;
        let index = self.field("errors", "length")?;
        self.append_model_error(report)?;
        self.append_attempts(js.get(report, "attempts")?)?;
        Ok(index)
    }

    fn append_attempts(&self, attempts: J::Value) -> JsResult<J, ()> {
        let js = self.js;
        let symbol = js.get(&js.global_value("Symbol")?, "iterator")?;
        let factory = js.call(&js.global_value("Reflect")?, "get", &[attempts.clone(), symbol])?;
        let iterator = js.invoke(&factory, &attempts, &[])?;
        let next = js.get(&iterator, "next")?;
        loop {
            let item = js.invoke(&next, &iterator, &[])?;
            if js.truthy(&js.get(&item, "done")?) {
                return Ok(());
            }
            let attempt = js.get(&item, "value")?;
            if let Err(error) = self.append_model_error(&attempt) {
                return Err(self.close_attempts(&iterator, error)?);
            }
        }
    }

    fn close_attempts(&self, iterator: &J::Value, error: J::Error) -> JsResult<J, J::Error> {
        let js = self.js;
        let original = js.caught(error)?;
        if let Err(ignored) = js.opt_call(iterator, "return", &[]) {
            js.caught(ignored)?;
        }
        Ok(js.throw(original))
    }

    fn append_model_error(&self, source: &J::Value) -> JsResult<J, ()> {
        let js = self.js;
        if !js.is_undefined(&js.get(source, "error")?) {
            self.call("errors", "push", &[js.get(source, "error")?])?;
        }
        Ok(())
    }

    fn apply_usage(&self, report: &J::Value, request: J::Value, plan: &Value) -> JsResult<J> {
        let js = self.js;
        let index = to_host(js, plan.get(0).unwrap_or(&Value::Null))?;
        let action = to_host(js, plan.get(1).unwrap_or(&Value::Null))?;
        let bound = js.array(&[self.state.clone(), report.clone(), action.clone()])?;
        let owned = super::Rc::clone(&self.owned);
        let finish = callback_with(js, &bound, move |js, data, args| {
            let ledger = Self {
                js,
                state: js.get(&data, "0")?,
                owned: super::Rc::clone(&owned),
            };
            let result = args.first().cloned().unwrap_or_else(|| js.undefined());
            ledger.accept_model(js.get(&data, "1")?, js.get(&data, "2")?, &result)
        })?;
        let owned = super::Rc::clone(&self.owned);
        let closed = js.function(move |_| Ok(js.boolean(owned.lifecycle.borrow().closed())))?;
        let input = js.record(&[
            ("report", report.clone()),
            ("request", request),
            ("action", action),
            ("usagePolicy", self.get("usagePolicy")?),
            ("runId", self.get("runId")?),
            ("errors", self.get("errors")?),
            ("policyErrorIndex", index),
            ("signal", self.field("estimationClosed", "signal")?),
            ("closed", closed),
            ("finish", finish),
        ])?;
        self.hook("applyModelCallUsagePolicy", &[input])
    }

    fn accept_model(&self, report: J::Value, action: J::Value, result: &J::Value) -> JsResult<J> {
        let js = self.js;
        let accepted = js.get(result, "accepted")?;
        let input = json!({
            "closed": from_host(js, js.get(result, "closed")?)?,
            "usageRequired": from_host(js, js.get(result, "usageRequired")?)?,
            "action": from_host(js, action)?, "budget": self.effect("budget")?,
            "projected": !js.equal(&accepted, &report),
        });
        let mut decision = None;
        let flags = self.run("ledgerAcceptModel", input, |step, value| {
            match step {
                "chargeProjection" => self.charge(js.record(&[
                    ("estimated", js.get(&accepted, "estimated")?),
                    ("coverage", js.get(&accepted, "coverage")?),
                    ("authoritative", js.boolean(false)),
                ])?)?,
                "store" => {
                    self.call(
                        "modelCalls",
                        "set",
                        &[js.get(&accepted, "modelCallId")?, accepted.clone()],
                    )?;
                }
                "billed" => return from_host(js, js.get(&accepted, "possiblyBilledAttemptsWithoutUsage")?),
                _ => decision = Some(self.accepted_decision(&accepted, &value)?),
            }
            Ok(Value::Null)
        })?;
        decision.map_or_else(|| self.usage_decision(report, &flags), Ok)
    }

    fn accepted_decision(&self, accepted: &J::Value, value: &Value) -> JsResult<J> {
        let flags = value.get(0).unwrap_or(&Value::Null);
        let decision = freeze(self.js, self.usage_decision(accepted.clone(), flags)?)?;
        if value.get(1) == Some(&Value::Bool(true)) {
            self.latch(&decision)?;
        }
        Ok(decision)
    }

    fn usage_decision(&self, report: J::Value, flags: &Value) -> JsResult<J> {
        let js = self.js;
        let result = js.record(&[("report", report)])?;
        js.spread(&result, to_host(js, flags)?)?;
        Ok(result)
    }

    fn latch(&self, decision: &J::Value) -> JsResult<J, ()> {
        if self.js.nullish(&self.get("usageStop")?) {
            self.set("usageStop", decision.clone())?;
        }
        Ok(())
    }
}
