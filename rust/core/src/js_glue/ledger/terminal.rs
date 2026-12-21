use super::{Js, JsResult, Ledger, Value, freeze, json, promise, to_host};
use super::{Rc, operation::Operation};
use crate::{
    accounting::{
        operation_kinds::OPERATION_KINDS,
        policy::{TerminalDelivery, terminal_delivery},
        rollup::{OPERATION_WIDTH, operation_status_rollup},
    },
    js_glue::promise::Scope,
};

impl<J: Js> Ledger<J> {
    pub(super) fn finalize(&self, input: [J::Value; 3]) -> JsResult<J> {
        let js = self.js;
        let report = self.get("finalReport")?;
        if !js.is_undefined(&report) {
            return js.call(&js.global_value("Promise")?, "resolve", &[report]);
        }
        let pending = self.get("finalizing")?;
        if !js.is_undefined(&pending) {
            return Ok(pending);
        }
        let ledger = Self {
            js,
            state: self.state.clone(),
            owned: Rc::clone(&self.owned),
        };
        let pending = promise(js, |scope| async move { ledger.finalize_once(input, &scope).await })?;
        self.set("finalizing", pending.clone())?;
        Ok(pending)
    }

    async fn finalize_once(&self, [status, completed, error]: [J::Value; 3], scope: &Scope<J>) -> JsResult<J> {
        let js = self.js;
        let mut position = 0;
        let mut current = None;
        let mut end = js.undefined();
        let checkpoint = self.run("ledgerFinalize", self.effect("mode")?, |step, payload| {
            match step {
                "close" => self.close_ledger(&error)?,
                "unfinished" => {
                    current = self.next_unfinished(&mut position);
                    return Ok(current
                        .as_ref()
                        .map_or(Value::Null, |operation| json!([operation.kind, operation.id])));
                }
                "missing" => self.close_missing(current.as_deref(), to_host(js, &payload)?)?,
                "end" => end = self.end_run_span(status.clone(), completed.clone())?,
                _ => self.capture(js.get(&end, "event")?)?,
            }
            Ok(Value::Null)
        })?;
        if checkpoint == true {
            self.checkpoint(&js.get(&end, "event")?, scope).await?;
        }
        let report = self.final_report(&end)?;
        self.set("finalReport", report.clone())?;
        Ok(report)
    }

    fn close_ledger(&self, error: &J::Value) -> JsResult<J, ()> {
        let js = self.js;
        self.owned.lifecycle.borrow_mut().close();
        self.call(
            "estimationClosed",
            "abort",
            &[js.new_instance("Error", &[js.string("run ledger closed")])?],
        )?;
        if !js.is_undefined(error) {
            self.record_error(error.clone())?;
        }
        Ok(())
    }

    fn next_unfinished(&self, position: &mut usize) -> Option<Rc<Operation<J>>> {
        while let Some(operation) = self.owned.operations.borrow().at(*position) {
            *position += 1;
            if self.owned.lifecycle.borrow_mut().close_open_operation(operation.slot) {
                return Some(operation);
            }
        }
        None
    }

    fn close_missing(&self, operation: Option<&Operation<J>>, message: J::Value) -> JsResult<J, ()> {
        let js = self.js;
        let operation = operation.ok_or_else(|| js.error("Error", "Expected an unfinished ledger operation"))?;
        let error = self.hook("accountingError", &[message, js.string("OPERATION_TERMINAL_MISSING")])?;
        self.call("errors", "push", std::slice::from_ref(&error))?;
        let [ended, monotonic] = self.clock()?;
        operation.error.replace(Some(error.clone()));
        let Some(span) = &operation.span else {
            return self.reserve_sequence();
        };
        let duration = self.duration(&js.number(operation.started_monotonic), &monotonic);
        let status = js.string("unknown");
        js.call_static(span, "end", &[status.clone(), ended, monotonic])?;
        let data = js.record_static(&[
            ("status", status),
            ("durationMs", duration),
            ("error", self.hook("errorData", &[error])?),
        ])?;
        self.emit_operation(operation, "end", data)
    }

    fn end_run_span(&self, status: J::Value, completed: J::Value) -> JsResult<J> {
        let js = self.js;
        let status_text = js.text(&status).unwrap_or_default();
        let status = js.string(self.owned.lifecycle.borrow().final_status(&status_text));
        let [ended, monotonic] = self.clock()?;
        let duration = self.duration(&self.get("startedMonotonic")?, &monotonic);
        let usage = self.hook(
            "aggregateUsage",
            &[
                self.array_from(self.call("modelCalls", "values", &[])?)?,
                self.get("errors")?,
            ],
        )?;
        let counts = self.operation_counts()?;
        let event = if self.owned.observes.get() {
            self.call("runSpan", "end", &[status.clone(), ended.clone(), monotonic])?;
            let data = js.record_static(&[
                ("status", status.clone()),
                ("durationMs", duration.clone()),
                ("completed", completed),
                ("usage", usage.clone()),
                ("operationCounts", counts.clone()),
                ("errorCount", self.field("errors", "length")?),
            ])?;
            self.event("sdk.agent.run", "end", [self.field("runSpan", "correlation")?, data])?
        } else {
            self.reserve_sequence()?;
            js.undefined()
        };
        js.record(&[
            ("endedAt", ended),
            ("durationMs", duration),
            ("status", status),
            ("usage", usage),
            ("operationCounts", counts),
            ("event", event),
        ])
    }

    fn final_report(&self, end: &J::Value) -> JsResult<J> {
        let js = self.js;
        let delivery = self.hook(
            "deliverySummary",
            &[self.get("port")?, self.get("mode")?, self.get("tracker")?],
        )?;
        let model_calls = self.array_from(self.call("modelCalls", "values", &[])?)?;
        let reports = js
            .elements(&model_calls)?
            .into_iter()
            .map(|report| {
                let copy = js.object()?;
                js.spread(&copy, report)?;
                js.set(&copy, "delivery", &delivery)?;
                self.hook("deepFreeze", &[copy])
            })
            .collect::<JsResult<J, Vec<_>>>()?;
        self.hook(
            "deepFreeze",
            &[js.record(&[
                ("runId", self.get("runId")?),
                ("traceId", self.get("traceId")?),
                ("startedAt", self.get("startedAt")?),
                ("endedAt", js.get(end, "endedAt")?),
                ("durationMs", js.get(end, "durationMs")?),
                ("status", js.get(end, "status")?),
                ("usage", js.get(end, "usage")?),
                ("modelCalls", js.array(&reports)?),
                ("operationCounts", js.get(end, "operationCounts")?),
                ("errors", freeze(js, self.array_from(self.get("errors")?)?)?),
                ("delivery", delivery),
            ])?],
        )
    }

    async fn checkpoint(&self, event: &J::Value, scope: &Scope<J>) -> JsResult<J, ()> {
        self.adjust("pending", 1.0)?;
        if let Err(error) = self.checkpoint_once(event, scope).await {
            self.adjust("pending", -1.0)?;
            self.delivery_error(error)?;
            self.audit_failure(terminal_delivery(false, false, self.effect("mode")? == "audit"))?;
        }
        scope.checkpoint().await
    }

    async fn checkpoint_once(&self, event: &J::Value, scope: &Scope<J>) -> JsResult<J, ()> {
        let js = self.js;
        let raw = if js.is_undefined(&self.field("port", "checkpoint")?) {
            js.record(&[
                ("eventId", js.get(event, "eventId")?),
                ("status", js.string("rejected")),
                ("durable", js.boolean(false)),
                ("boundary", js.string("none")),
                ("reason", js.string("exporter-unavailable")),
            ])?
        } else {
            self.capture_checkpoint(event, scope).await?
        };
        self.adjust("pending", -1.0)?;
        let receipt = self.receipt(event, raw)?;
        let status = js.text(&js.get(&receipt, "status")?).unwrap_or_default();
        let accepted = status == "accepted";
        let durable = accepted && js.truthy(&js.get(&receipt, "durable")?);
        let terminal = terminal_delivery(accepted, durable, !durable && self.effect("mode")? == "audit");
        if terminal != TerminalDelivery::Accepted {
            let error = self.hook(
                "accountingError",
                &[
                    js.string(&format!("run terminal checkpoint was {status}")),
                    js.string("OBSERVABILITY_CAPTURE_REJECTED"),
                ],
            )?;
            self.last_failure(error)?;
            self.audit_failure(terminal)?;
        }
        Ok(())
    }

    fn audit_failure(&self, terminal: TerminalDelivery) -> JsResult<J, ()> {
        self.js.set(
            &self.get("owner")?,
            "terminalAuditFailure",
            &self.js.boolean(terminal == TerminalDelivery::AuditFailed),
        )
    }

    async fn capture_checkpoint(&self, event: &J::Value, scope: &Scope<J>) -> JsResult<J> {
        let pending = self.call("port", "checkpoint", std::slice::from_ref(event))?;
        scope.wait_result(Ok(pending)).await
    }

    fn operation_counts(&self) -> JsResult<J> {
        let js = self.js;
        let mut rows = self
            .owned
            .operations
            .borrow()
            .rows()
            .iter()
            .filter_map(|operation| status_row(&operation.kind, self.operation_status(operation).unwrap_or("unknown")))
            .collect::<Vec<_>>();
        let reports = self.array_from(self.call("modelCalls", "values", &[])?)?;
        for report in js.elements(&reports)? {
            rows.extend(status_row(
                "model-call",
                &js.text(&js.get_static(&report, "status")?).unwrap_or_default(),
            ));
            let attempts = self.array_from(js.get_static(&report, "attempts")?)?;
            for attempt in js.elements(&attempts)? {
                rows.extend(status_row(
                    "provider-attempt",
                    &js.text(&js.get_static(&attempt, "status")?).unwrap_or_default(),
                ));
            }
        }
        let counts = operation_status_rollup(&rows);
        let fields = ["total", "success", "error", "aborted", "rejected", "unknown"];
        let result = Value::Object(
            OPERATION_KINDS
                .into_iter()
                .zip(counts.as_chunks::<OPERATION_WIDTH>().0)
                .map(|(kind, counts)| {
                    let row = Value::Object(
                        fields
                            .into_iter()
                            .zip(counts)
                            .map(|(field, count)| (field.into(), json!(count)))
                            .collect(),
                    );
                    (kind.into(), row)
                })
                .collect(),
        );
        freeze(js, to_host(js, &result)?)
    }
}

fn status_row(kind: &str, status: &str) -> Option<u8> {
    let kind = OPERATION_KINDS.iter().position(|&known| known == kind)?;
    let status = match status {
        "success" => 1,
        "error" => 2,
        "aborted" => 3,
        "rejected" => 4,
        "unknown" => 5,
        _ => return None,
    };
    u8::try_from(kind * OPERATION_WIDTH + status).ok()
}
