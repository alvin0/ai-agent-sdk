use super::{Js, JsResult, counters, hook, to_host};
use crate::js_glue::{
    callback::CallbackScope,
    promise::{Scope, promise},
};
use std::{cell::RefCell, rc::Rc};

use crate::accounting::policy::{UsageDiagnostic, usage_diagnostic};

const MISSING: &str = "USAGE_MISSING";
const REQUIRED: &str = "USAGE_REQUIRED";
const DEADLINE: &str = "usage estimation deadline exceeded";

pub(super) fn apply<J: Js>(js: J, input: J::Value, hooks: J::Value) -> JsResult<J> {
    let usage = Usage { js, input, hooks };
    let report = usage.get("report")?;
    let action = js.numeric(&usage.get("action")?).unwrap_or(f64::NAN);
    if action == 1.0 {
        return promise(js, |scope| usage.estimate(scope, report));
    }
    let mut diagnostic = usage_diagnostic(action, false);
    if diagnostic == Some(UsageDiagnostic::Missing) {
        let error = js.get_static(&report, "error")?;
        let already_missing = js.equal(&js.opt_get_static(&error, "code")?, &js.string(MISSING));
        diagnostic = usage_diagnostic(action, already_missing);
    }
    if let Some(diagnostic) = diagnostic {
        usage.diagnostic(diagnostic.message(), diagnostic.code(), None)?;
    }
    usage.finish(report, diagnostic == Some(UsageDiagnostic::Required), false)
}

enum Estimate<Value> {
    Accepted(Value),
    Closed(Value),
}

struct Usage<J: Js> {
    js: J,
    input: J::Value,
    hooks: J::Value,
}

impl<J: Js> Usage<J> {
    fn get(&self, key: &'static str) -> JsResult<J> {
        self.js.get_static(&self.input, key)
    }

    fn invoke(&self, method: &'static str, args: &[J::Value]) -> JsResult<J> {
        self.js.invoke(&self.get(method)?, &self.input, args)
    }

    fn finish(&self, report: J::Value, required: bool, closed: bool) -> JsResult<J> {
        let js = self.js;
        self.invoke(
            "finish",
            &[js.record(&[
                ("accepted", report),
                ("usageRequired", js.boolean(required)),
                ("closed", js.boolean(closed)),
            ])?],
        )
    }

    fn diagnostic(&self, message: &str, code: &str, cause: Option<J::Value>) -> JsResult<J, ()> {
        let js = self.js;
        let mut args = vec![js.string(message), js.string(code)];
        args.extend(cause);
        let errors = self.get("errors")?;
        let index = self.get("policyErrorIndex")?;
        let value = hook(js, &self.hooks, "accountingError", &args)?;
        js.call_static(&errors, "splice", &[index, js.number(0.0), value])?;
        Ok(())
    }

    async fn estimate(self, scope: Scope<J>, report: J::Value) -> JsResult<J> {
        let js = self.js;
        let projected = self.scoped_estimate(&scope, &report).await;
        match projected {
            Ok(Estimate::Accepted(accepted)) => self.finish(accepted, false, false),
            Ok(Estimate::Closed(finished)) => Ok(finished),
            Err(error) => {
                let error = js.caught(error)?;
                let closed = js.invoke(&self.get("closed")?, &js.undefined(), &[])?;
                if js.truthy(&closed) {
                    return self.finish(report, true, true);
                }
                self.diagnostic(
                    "usage estimation failed after a provider response",
                    REQUIRED,
                    Some(error),
                )?;
                self.finish(report, true, false)
            }
        }
    }

    async fn scoped_estimate(&self, scope: &Scope<J>, report: &J::Value) -> JsResult<J, Estimate<J::Value>> {
        let js = self.js;
        let request = self.get("request")?;
        let controller = js.new_instance("AbortController", &[])?;
        let signal = self.get("signal")?;
        let request_signal = js.get_static(&request, "signal")?;
        let values = if js.is_undefined(&request_signal) {
            vec![signal]
        } else {
            vec![signal, js.get_static(&request, "signal")?]
        };
        let caller = js.combine_abort_signals(&values)?;
        let signal = js.combine_abort_signals(&[caller.clone(), js.get_static(&controller, "signal")?])?;
        let result = self.project(scope, report, [request, caller, signal]).await;
        let result = result.or_else(|error| {
            let reason = js.caught(error)?;
            if js.is_instance(&reason, &js.global_value("Error")?)?
                && js.equal(&js.get_static(&reason, "message")?, &js.string(DEADLINE))
            {
                js.call_static(&controller, "abort", std::slice::from_ref(&reason))?;
            }
            Err(js.throw(reason))
        });
        let reason = js.new_instance("Error", &[js.string("usage estimation scope closed")])?;
        js.call_static(&controller, "abort", &[reason])?;
        result
    }

    async fn project(
        &self,
        scope: &Scope<J>,
        report: &J::Value,
        [request, caller, signal]: [J::Value; 3],
    ) -> JsResult<J, Estimate<J::Value>> {
        let js = self.js;
        let policy = self.get("usagePolicy")?;
        let timeout = js.record(&[("timeoutMs", js.get_static(&policy, "estimateTimeoutMs")?)])?;
        let data = js.record(&[
            ("request", request),
            ("report", report.clone()),
            ("runId", self.get("runId")?),
            ("signal", signal),
        ])?;
        let raw = Rc::new(RefCell::new(js.undefined()));
        let mut callbacks = CallbackScope::new(js);
        let target = js.record(&[
            (
                "estimateUsage",
                estimator_callback(js, &mut callbacks, [data, policy], Rc::clone(&raw))?,
            ),
            ("ledger.usageClosed", self.get("closed")?),
            (
                "ledger.estimateCounters",
                callbacks.function(move |_| {
                    let value = raw.borrow().clone();
                    to_host(js, &counters(js, &value, true)?)
                })?,
            ),
            ("ledger.reportedCounters", {
                let report = report.clone();
                callbacks.function(move |_| to_host(js, &counters(js, &js.get_static(&report, "reported")?, true)?))?
            }),
        ])?;
        let projection = scope
            .wait_result(hook(
                js,
                &self.hooks,
                "agentTask",
                &[js.string("ledgerEstimate"), timeout, target, caller, js.boolean(true)],
            ))
            .await?;
        if js.truthy(&js.get_static(&projection, "closed")?) {
            return self.finish(report.clone(), true, true).map(Estimate::Closed);
        }
        let accepted = js.object()?;
        js.spread(&accepted, report.clone())?;
        for key in ["coverage", "estimated"] {
            js.set(&accepted, key, &js.get_static(&projection, key)?)?;
        }
        js.set(&accepted, "authoritative", &js.boolean(false))?;
        hook(js, &self.hooks, "deepFreeze", &[accepted]).map(Estimate::Accepted)
    }
}

fn estimator_callback<J: Js>(
    js: J,
    callbacks: &mut CallbackScope<J>,
    [data, policy]: [J::Value; 2],
    raw: Rc<RefCell<J::Value>>,
) -> JsResult<J> {
    callbacks.function(move |_| {
        let (data, policy, raw) = (data.clone(), policy.clone(), Rc::clone(&raw));
        promise(js, |scope| async move {
            let estimator = js.get_static(&policy, "estimator")?;
            if js.is_undefined(&estimator) {
                return Err(js.error("TypeError", "estimate usage policy requires an estimator"));
            }
            scope.checkpoint().await?;
            let signal = js.get_static(&data, "signal")?;
            js.call_static(&signal, "throwIfAborted", &[])?;
            let report = js.get_static(&data, "report")?;
            let mut fields = vec![("runId", js.get_static(&data, "runId")?)];
            for key in ["modelCallId", "provider", "model"] {
                fields.push((key, js.get_static(&report, key)?));
            }
            fields.extend([
                ("request", js.get_static(&data, "request")?),
                ("report", report),
                ("signal", signal),
            ]);
            let result = scope
                .wait_result(js.call_static(&estimator, "estimate", &[js.record(&fields)?]))
                .await?;
            raw.replace(result);
            Ok(js.undefined())
        })
    })
}
