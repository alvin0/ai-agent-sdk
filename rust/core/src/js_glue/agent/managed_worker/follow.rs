use super::{Js, JsResult, Worker, promise};

impl<J: Js> Worker<J> {
    pub(super) fn follow(&self, running: J::Value) -> JsResult<J> {
        let js = self.js;
        js.call(&running, "catch", &[js.function(move |_| Ok(js.undefined()))?])?;
        let context = js.record(&[("name", self.name()?), ("running", running)])?;
        self.task(
            "follow",
            context,
            &[
                ("awaitRun", |worker, context, _| {
                    let js = worker.js;
                    promise(js, |scope| async move {
                        let result = scope.wait_result(js.get(&context, "running")).await?;
                        js.set(&context, "response", &result)?;
                        Ok(js.undefined())
                    })
                }),
                ("reportable", |worker, _, _| {
                    let js = worker.js;
                    Ok(js.boolean(
                        !js.equal(&worker.get("status")?, &js.string("closed")) && !js.truthy(&worker.get("closing")?),
                    ))
                }),
                ("deadline", |worker, _, _| worker.deadline()),
                ("duration", |worker, _, _| worker.duration()),
                ("failure", |worker, context, _| {
                    let js = worker.js;
                    let required = js.get(&worker.option("options")?, "requireWorkerText")?;
                    worker.helper(
                        "failureOf",
                        &[
                            js.get(&context, "response")?,
                            js.boolean(js.equal(&required, &js.boolean(true))),
                        ],
                    )
                }),
                ("partial", |worker, context, _| {
                    let js = worker.js;
                    let text = js.get(&js.get(&context, "response")?, "text")?;
                    Ok(js.boolean(!js.equal(&js.call(&text, "trim", &[])?, &js.string(""))))
                }),
                ("recordResponse", |worker, context, input| worker.report(context, input)),
                ("runFailed", |worker, context, _| worker.rejected(context)),
            ],
        )
    }

    fn deadline(&self) -> JsResult<J> {
        let js = self.js;
        Ok(js.boolean(js.equal(&js.opt_get(&self.get("deadline")?, "aborted")?, &js.boolean(true))))
    }

    fn duration(&self) -> JsResult<J> {
        self.js.global_call("String", &[self.option("workerTimeoutMs")?])
    }

    fn error_status(&self, response: J::Value) -> JsResult<J> {
        let js = self.js;
        self.policy("teamManagedWorkerFailureStatus", move |worker, kind| {
            if kind == "deadline" {
                return worker.deadline();
            }
            if worker.run_aborted(&response)? {
                return Ok(js.boolean(true));
            }
            js.get(&worker.controller_signal()?, "aborted")
        })
    }

    fn run_aborted(&self, response: &J::Value) -> JsResult<J, bool> {
        let js = self.js;
        if js.nullish(response) {
            return Ok(false);
        }
        let reason = js.get(&js.get(response, "outcome")?, "reason")?;
        Ok(js.equal(&js.get(&reason, "kind")?, &js.string("aborted")))
    }

    fn rejected(&self, context: J::Value) -> JsResult<J> {
        let js = self.js;
        let state = context.clone();
        let message = self.policy("teamWorkerRejected", move |worker, kind| match kind {
            "deadline" => worker.deadline(),
            "duration" => worker.duration(),
            "name" => js.opt_get(&js.get(&state, "thrown")?, "name"),
            _ => worker.error_message(js.get(&state, "thrown")?),
        })?;
        let status = self.error_status(js.get(&context, "response")?)?;
        self.failed(message, status)
    }

    pub(super) fn failed(&self, message: J::Value, status: J::Value) -> JsResult<J> {
        let js = self.js;
        self.set("status", &js.string("failed"))?;
        self.set("error", &message)?;
        self.helper("recordEvidence", std::slice::from_ref(&self.runtime))?;
        let name = self.name()?;
        let handoff = js.is_undefined(&status);
        if handoff {
            self.unhold()?;
        }
        let publish = || {
            if handoff {
                self.mark_pending(&name)?;
            }
            let outcome = js.record(&[("kind", js.string("failed")), ("message", message)])?;
            if !handoff {
                js.define(&outcome, "status", &status)?;
            }
            js.call(&self.option("team")?, "recordOutcome", &[name, outcome])
        };
        if let Err(error) = publish() {
            js.caught(error)?;
        }
        Ok(js.undefined())
    }

    fn report(&self, context: J::Value, input: J::Value) -> JsResult<J> {
        let js = self.js;
        let message = js.get(&input, "message")?;
        let succeeded = js.truthy(&js.get(&input, "completed")?);
        let partial = js.truthy(&js.get(&input, "partial")?);
        let response = js.get(&context, "response")?;
        let text = js.get(&response, "text")?;
        let outcome = js.get(&response, "outcome")?;
        let report = js.get(&response, "report")?;
        let evidence = js.record(&[("text", text)])?;
        if succeeded && !js.is_undefined(&js.get(&outcome, "completion")?) {
            let structured = js.get(&outcome, "completion")?;
            if !js.is_undefined(&structured) {
                js.define(&evidence, "structured", &structured)?;
            }
        }
        self.set("status", &js.string(if succeeded { "completed" } else { "failed" }))?;
        self.set("error", &message)?;
        let name = js.get(&context, "name")?;
        if succeeded || partial {
            let result = self.worker_result(name.clone(), evidence.clone(), succeeded.then_some(outcome))?;
            self.set("result", &result)?;
        }
        self.helper("recordEvidence", std::slice::from_ref(&self.runtime))?;
        let team = self.option("team")?;
        let record = js.get(&team, "recordOutcome")?;
        let published = if succeeded {
            let outcome = js.record(&[("kind", js.string("completed"))])?;
            js.spread(&outcome, evidence)?;
            outcome
        } else {
            let outcome = js.record(&[
                ("kind", js.string("failed")),
                ("message", message),
                ("status", self.error_status(response)?),
            ])?;
            if !js.is_undefined(&self.get("result")?) {
                js.define(&outcome, "text", &js.get(&self.get("result")?, "text")?)?;
            }
            outcome
        };
        js.invoke(&record, &team, &[name, published, report])
    }

    fn worker_result(&self, name: J::Value, evidence: J::Value, completed: Option<J::Value>) -> JsResult<J> {
        let js = self.js;
        let result = js.record(&[
            ("worker", name),
            ("agentId", js.get(&js.get(&self.get("session")?, "definition")?, "id")?),
            ("conversationId", js.get(&self.get("session")?, "conversationId")?),
        ])?;
        js.spread(&result, evidence)?;
        let succeeded = if let Some(outcome) = completed {
            js.get(&outcome, "completed")?
        } else {
            js.boolean(false)
        };
        js.define(&result, "succeeded", &succeeded)?;
        js.call(&js.global_value("Object")?, "freeze", &[result])
    }
}
