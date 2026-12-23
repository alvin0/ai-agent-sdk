mod usage;

use super::{Call, freeze};
use crate::runtime::policy::call_first_output_ms;
use crate::{
    accounting::policy::{TerminalDelivery, terminal_delivery},
    js_glue::{Js, JsResult, promise::Scope},
};
use usage::Summary;

impl<J: Js> Call<J> {
    pub(super) async fn finalize(&self, scope: &Scope<J>) -> JsResult<J, ()> {
        let result = self.publish(scope).await;
        self.finished.set(true);
        result
    }

    async fn publish(&self, scope: &Scope<J>) -> JsResult<J, ()> {
        let js = self.js;
        let ended = self.timestamp()?;
        let now = self.now()?;
        self.close_attempts(&ended)?;
        let attempts = js.call_static(&self.get("accounting")?, "reportedAttempts", &[])?;
        let summary = self.summarize(now, &attempts, false)?;
        let end_data = js.record_static(&[
            ("status", js.string(self.status.get())),
            ("durationMs", js.number(summary.duration)),
        ])?;
        self.set_optional(&end_data, "finishReason", self.reason.borrow().clone())?;
        js.extend(&end_data, &[("dispatchState", self.attempt_dispatch(&attempts)?)])?;
        js.extend(&end_data, &[("coverage", summary.coverage.clone())])?;
        let reported = js.object()?;
        js.spread(&reported, summary.reported.clone())?;
        js.extend(&end_data, &[("reported", reported.clone())])?;
        js.extend(&end_data, &[("attemptCount", js.get_static(&attempts, "length")?)])?;
        let event = js.call_static(&self.host, "makeEvent", &[js.string("end"), end_data])?;
        let mode = self.get("mode")?;
        let owner = js.get_static(&self.get("effectiveContext")?, "terminalCheckpointOwner")?;
        let checkpoint = (js.nullish(&owner) || self.is(&owner, "model-call")) && !self.is(&mode, "operational");
        let audit_failure = if checkpoint {
            self.checkpoint(scope, event, self.is(&mode, "audit")).await?
        } else {
            js.call_static(&self.host, "capture", &[event])?;
            false
        };
        let report = self.make_report(summary, &ended, attempts)?;
        if let Some(completion) = self.report.take() {
            completion.finish(js, Ok(report.clone()));
        }
        if audit_failure {
            let constructor = js.get_static(&self.hooks, "ModelCallObservationError")?;
            let error = js.construct(
                &constructor,
                &[
                    js.string("audit observation checkpoint failed after model-call finalization"),
                    report,
                ],
            )?;
            return Err(js.throw(error));
        }
        Ok(())
    }

    pub(super) fn unsettled_report(&self) -> JsResult<J> {
        let js = self.js;
        let ended = self.timestamp()?;
        let now = self.now()?;
        let attempts = js.call_static(
            &self.get("accounting")?,
            "unsettledAttempts",
            &[ended.clone(), js.number(now)],
        )?;
        let summary = self.summarize(now, &attempts, true)?;
        let report = self.make_report(summary, &ended, attempts)?;
        let result = js.object()?;
        js.spread(&result, report)?;
        js.set_static(&result, "status", &js.string("unknown"))?;
        js.set_static(&result, "authoritative", &js.boolean(false))?;
        let error = self.error_record(
            "ModelError",
            js.string("Model stream did not settle before the teardown deadline"),
            "MODEL_TEARDOWN_TIMEOUT",
        )?;
        js.set_static(&result, "error", &error)?;
        freeze(js, result)
    }

    fn close_attempts(&self, ended: &J::Value) -> JsResult<J, ()> {
        let js = self.js;
        let accounting = self.get("accounting")?;
        if self.status.get() == "unknown" && self.error.borrow().is_none() {
            self.set_error(self.error_record(
                "OperationTerminalError",
                js.string("model call closed without a terminal finish reason"),
                "OPERATION_TERMINAL_MISSING",
            )?);
        }
        let keys = js.call_static(&accounting, "openEnds", &[])?;
        for close in js.elements(&keys)? {
            let status = if self.status.get() == "aborted" {
                "aborted"
            } else {
                "unknown"
            };
            let terminal =
                js.record_static(&[("status", js.string(status)), ("dispatchState", self.dispatch_state()?)])?;
            self.set_optional(&terminal, "error", self.error.borrow().clone())?;
            js.invoke(&close, &js.undefined(), &[terminal])?;
        }
        let span = self.get("span")?;
        let scope = self.get("scope")?;
        let result = (|| {
            js.call_static(
                &span,
                "end",
                &[
                    js.string(self.status.get()),
                    ended.clone(),
                    js.call_static(&scope, "monotonicMs", &[])?,
                ],
            )
        })();
        if let Err(error) = result {
            self.record_delivery_error(js.caught(error)?)?;
        }
        Ok(())
    }

    fn make_report(&self, summary: Summary<J>, ended: &J::Value, attempts: J::Value) -> JsResult<J> {
        let js = self.js;
        let input = self.get("input")?;
        let options = js.get_static(&input, "options")?;
        let correlation = js.get_static(&self.get("span")?, "correlation")?;
        let report = js.record_static(&[
            ("runId", self.get("runId")?),
            ("traceId", js.get_static(&correlation, "traceId")?),
            ("modelCallId", self.get("modelCallId")?),
            ("spanId", js.get_static(&correlation, "spanId")?),
            ("provider", js.get_static(&options, "provider")?),
        ])?;
        for key in ["providerFamily", "providerPluginId"] {
            self.set_optional(&report, key, Some(js.get(&input, key)?))?;
        }
        js.extend(&report, &[("model", js.get_static(&options, "model")?)])?;
        js.extend(&report, &[("status", js.string(self.status.get()))])?;
        js.extend(&report, &[("startedAt", self.get("startedAt")?)])?;
        js.extend(&report, &[("endedAt", ended.clone())])?;
        js.extend(&report, &[("durationMs", js.number(summary.duration))])?;
        if let Some(first) = self.first_output.get() {
            let started = self.number(&self.get("startedMonotonic")?);
            let first = call_first_output_ms(started, first, summary.duration);
            js.extend(&report, &[("firstOutputMs", js.number(first))])?;
        }
        self.set_optional(&report, "finishReason", self.reason.borrow().clone())?;
        js.extend(&report, &[("dispatchState", self.attempt_dispatch(&attempts)?)])?;
        js.extend(&report, &[("coverage", summary.coverage.clone())])?;
        js.extend(&report, &[("reported", summary.reported.clone())])?;
        self.add_report_attempts(&report, attempts, &summary.coverage)?;
        let authoritative = !summary.overflow
            && (self.is(&summary.coverage, "complete") || self.is(&summary.coverage, "not-applicable"));
        js.extend(&report, &[("authoritative", js.boolean(authoritative))])?;
        let delivery = self.hook(
            "deliverySummary",
            &[self.get("port")?, self.get("mode")?, self.get("tracker")?],
        )?;
        js.extend(&report, &[("delivery", delivery.clone())])?;
        self.set_optional(&report, "error", self.error.borrow().clone())?;
        self.hook("trackUsageReportRow", &[self.hook("deepFreeze", &[report])?])
    }

    fn add_report_attempts(&self, report: &J::Value, attempts: J::Value, coverage: &J::Value) -> JsResult<J, ()> {
        let js = self.js;
        let ordered = js.call_static(&attempts, "slice", &[])?;
        let compare = js.function(move |[left, right, _]| {
            let number = |row| Ok(js.numeric(&js.get_static(row, "attemptNumber")?).unwrap_or(f64::NAN));
            Ok(js.number(number(&left)? - number(&right)?))
        })?;
        js.call_static(&ordered, "sort", &[compare])?;
        js.set_static(report, "attempts", &ordered)?;
        let billed = self.hook("billedAttemptsWithoutUsage", &[attempts, coverage.clone()])?;
        js.set_static(report, "possiblyBilledAttemptsWithoutUsage", &billed)
    }

    fn set_optional(&self, target: &J::Value, key: &str, value: Option<J::Value>) -> JsResult<J, ()> {
        if let Some(value) = value.filter(|value| !self.js.is_undefined(value)) {
            self.js.define(target, key, &value)?;
        }
        Ok(())
    }

    fn attempt_dispatch(&self, attempts: &J::Value) -> JsResult<J> {
        let js = self.js;
        let last = js.call_static(attempts, "at", &[js.number(-1.0)])?;
        let dispatch = js.opt_get_static(&last, "dispatchState")?;
        if js.nullish(&dispatch) {
            self.dispatch_state()
        } else {
            Ok(dispatch)
        }
    }

    async fn checkpoint(&self, scope: &Scope<J>, event: J::Value, audit: bool) -> JsResult<J, bool> {
        let js = self.js;
        let tracker = self.get("tracker")?;
        self.adjust(&tracker, "pending", 1.0)?;
        match self.receipt(scope, event).await {
            Ok(receipt) => {
                self.adjust(&tracker, "pending", -1.0)?;
                if let Err(error) = self.hook("applyReceipt", &[tracker.clone(), receipt.clone(), js.boolean(true)]) {
                    return self.checkpoint_error(&tracker, error, audit);
                }
                let status = js.get_static(&receipt, "status")?;
                let accepted = self.is(&status, "accepted");
                let plan = terminal_delivery(
                    accepted,
                    accepted && js.truthy(&js.get_static(&receipt, "durable")?),
                    audit,
                );
                if plan == TerminalDelivery::Accepted {
                    return Ok(false);
                }
                let message =
                    js.call_static(&js.string("terminal observation checkpoint was "), "concat", &[status])?;
                let failure =
                    self.error_record("ObservationCheckpointError", message, "OBSERVABILITY_CAPTURE_REJECTED")?;
                js.set_static(&tracker, "lastFailure", &failure)?;
                Ok(plan == TerminalDelivery::AuditFailed)
            }
            Err(error) => self.checkpoint_error(&tracker, error, audit),
        }
    }

    async fn receipt(&self, scope: &Scope<J>, event: J::Value) -> JsResult<J> {
        let js = self.js;
        let port = self.get("port")?;
        let receipt = if js.truthy(&js.get_static(&port, "checkpoint")?) {
            let payload = event.clone();
            let callback = js.function(move |_| js.call_static(&port, "checkpoint", std::slice::from_ref(&payload)))?;
            scope
                .wait_result(self.hook("observationAsyncEffect", &[js.string("checkpoint"), callback]))
                .await?
        } else {
            freeze(
                js,
                js.record_static(&[
                    ("eventId", js.get_static(&event, "eventId")?),
                    ("status", js.string("rejected")),
                    ("durable", js.boolean(false)),
                    ("boundary", js.string("none")),
                    ("reason", js.string("exporter-unavailable")),
                ])?,
            )?
        };
        self.hook("validateCaptureReceipt", &[receipt, js.get_static(&event, "eventId")?])
    }

    fn checkpoint_error(&self, tracker: &J::Value, error: J::Error, audit: bool) -> JsResult<J, bool> {
        self.adjust(tracker, "pending", -1.0)?;
        self.adjust(tracker, "rejected", 1.0)?;
        self.record_delivery_error(self.js.caught(error)?)?;
        Ok(audit)
    }

    fn adjust(&self, target: &J::Value, key: &str, delta: f64) -> JsResult<J, ()> {
        let js = self.js;
        let value = self.number(&js.get(target, key)?);
        js.set(target, key, &js.number(value + delta))
    }

    fn record_delivery_error(&self, error: J::Value) -> JsResult<J, ()> {
        self.js.set_static(
            &self.get("tracker")?,
            "lastFailure",
            &self.hook("safeErrorRecord", &[error])?,
        )
    }
}
