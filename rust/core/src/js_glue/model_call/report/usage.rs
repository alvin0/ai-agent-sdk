use super::Call;
use crate::js_glue::{Js, JsResult};

pub(super) struct Summary<J: Js> {
    pub duration: f64,
    pub coverage: J::Value,
    pub reported: J::Value,
    pub overflow: bool,
}

struct UsageFacts<J: Js> {
    combined: J::Value,
    pre_dispatch: bool,
    has_attempts: bool,
    overflow: bool,
}

impl<J: Js> Call<J> {
    pub(super) fn summarize(&self, now: f64, attempts: &J::Value, unsettled: bool) -> JsResult<J, Summary<J>> {
        let js = self.js;
        let no_attempts = self.number(&js.get_static(attempts, "length")?) == 0.0;
        let usage = self.usage.borrow().clone();
        let validation = match usage {
            Some(usage) if unsettled || !js.is_undefined(&usage) => {
                self.hook("validateUsageCounters", &[usage, js.boolean(true)])?
            }
            _ if unsettled => self.hook("validateUsageCounters", &[js.undefined(), js.boolean(true)])?,
            _ => js.undefined(),
        };
        let pre_dispatch = if unsettled {
            false
        } else {
            !js.truthy(&js.get_static(&self.get("input")?, "routePresent")?)
                || self.is(&self.dispatch_state()?, "not-sent")
        };
        let aggregate = if !no_attempts || unsettled {
            let projection = js.function(move |[value, _, _]| js.get_static(&value, "reported"))?;
            let rows = js.call_static(attempts, "map", &[projection])?;
            self.hook("addUsageCounters", &[rows])?
        } else {
            js.undefined()
        };
        let by_attempt = self.reported(&aggregate, "counters")?;
        let by_call = self.reported(&validation, "reported")?;
        let combined = self.hook("mergeUsageLowerBounds", &[by_attempt, by_call])?;
        let overflow = self.overflow(&aggregate)? || self.overflow(&validation)? || self.overflow(&combined)?;
        let reported = js.get_static(&combined, "reported")?;
        let coverage = if unsettled {
            self.unsettled_coverage(no_attempts, &reported)?
        } else {
            self.published_coverage(
                attempts,
                &validation,
                &UsageFacts {
                    combined,
                    pre_dispatch,
                    has_attempts: !no_attempts,
                    overflow,
                },
            )?
        };
        let duration = now - self.number(&self.get("startedMonotonic")?);
        let duration = if duration <= 0.0 { 0.0 } else { duration };
        Ok(Summary {
            duration,
            coverage,
            reported,
            overflow,
        })
    }

    fn reported(&self, value: &J::Value, field: &str) -> JsResult<J> {
        let reported = self.js.opt_get(value, field)?;
        if self.js.nullish(&reported) {
            self.js.object()
        } else {
            Ok(reported)
        }
    }

    fn overflow(&self, value: &J::Value) -> JsResult<J, bool> {
        Ok(self.js.truthy(&self.js.opt_get_static(value, "overflow")?))
    }

    fn unsettled_coverage(&self, no_attempts: bool, reported: &J::Value) -> JsResult<J> {
        let js = self.js;
        let has_usage = js.truthy(&self.hook("hasUsageCounters", std::slice::from_ref(reported))?);
        let pre_dispatch = no_attempts && !has_usage && self.is(&self.dispatch_state()?, "not-sent");
        Ok(js.string(if pre_dispatch {
            "not-applicable"
        } else if has_usage {
            "partial"
        } else {
            "missing"
        }))
    }

    fn published_coverage(&self, attempts: &J::Value, validation: &J::Value, facts: &UsageFacts<J>) -> JsResult<J> {
        let js = self.js;
        if facts.overflow && self.error.borrow().is_none() {
            self.remember_error(self.error_record(
                "UsageValidationError",
                js.string("provider usage counters overflowed safe integer aggregation"),
                "USAGE_COUNTER_OVERFLOW",
            )?);
        }
        let declared = js.get_static(&self.get("accounting")?, "declared")?;
        let mut coverage = self.hook(
            "modelCallCoverage",
            &[
                attempts.clone(),
                declared,
                validation.clone(),
                js.boolean(facts.pre_dispatch),
            ],
        )?;
        if facts.has_attempts
            && js.truthy(&js.get_static(&facts.combined, "supplemented")?)
            && self.is(&coverage, "complete")
        {
            coverage = js.string("partial");
        }
        if self.invalid_usage(validation)? {
            if self.error.borrow().is_none() {
                self.remember_error(self.hook("usageValidationError", &[validation.clone(), js.string("call")])?);
            }
            return Ok(coverage);
        }
        if self.is(&coverage, "missing") && self.error.borrow().is_none() {
            self.remember_error(self.error_record(
                "UsageMissingError",
                js.string("model call may have been dispatched but no provider usage was reported"),
                "USAGE_MISSING",
            )?);
        }
        Ok(coverage)
    }

    fn invalid_usage(&self, validation: &J::Value) -> JsResult<J, bool> {
        let js = self.js;
        if js.is_undefined(validation) {
            return Ok(false);
        }
        let invalid = js.get_static(validation, "invalidFields")?;
        Ok(self.number(&js.get_static(&invalid, "length")?) > 0.0 || self.overflow(validation)?)
    }
}
