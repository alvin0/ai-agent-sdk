use super::{Js, JsResult, Transaction};
use crate::js_glue::{agent::overlay, promise::Scope};

impl<J: Js> Transaction<J> {
    pub(super) fn start(&self) -> JsResult<J> {
        let js = self.host.js;
        let id = self.host.api("newCompactionId", &[])?;
        self.set("id", id.clone())?;
        let event = js.record(&[
            ("kind", js.string("compaction-start")),
            ("compactionId", id.clone()),
            ("trigger", self.get("trigger")?),
            ("at", now(js)?),
        ])?;
        js.call(&self.get("history")?, "append", &[event])?;
        Ok(id)
    }

    pub(super) fn checkpoint(&self, text: J::Value) -> JsResult<J> {
        let js = self.host.js;
        let producer = js.call(&js.string("agent-compaction:"), "concat", &[self.get("id")?])?;
        let source = js.record(&[("kind", js.string("app")), ("producer", producer)])?;
        let block = js.record(&[("type", js.string("text")), ("text", text)])?;
        let message = self.host.api(
            "createUserMessage",
            &[js.record(&[("source", source), ("content", js.array(&[block])?)])?],
        )?;
        self.set("checkpoint", message.clone())?;
        let mut shadowed = 0.0;
        for node in js.elements(&self.get("selected")?)? {
            let estimate = self.host.api("estimateMessageTokens", &[js.get(&node, "message")?])?;
            shadowed += js.numeric(&estimate).unwrap_or_default();
        }
        js.array(&[js.number(shadowed), self.host.api("estimateMessageTokens", &[message])?])
    }

    pub(super) fn commit(&self, result: J::Value) -> JsResult<J> {
        let js = self.host.js;
        let options = js.record(&[
            ("compactionId", self.get("id")?),
            ("summarized", self.attach_usage(result.clone())?),
            ("shadowedSeqs", freeze(js, js.get(&result, "shadowedSeqs")?)?),
            ("totalBefore", js.get(&result, "estimatedTokensBefore")?),
            ("estimatedTokensAfter", js.get(&result, "estimatedTokensAfter")?),
            ("thresholdTokens", js.get(&result, "thresholdTokens")?),
            (
                "estimatedNonCompactableTokens",
                js.get(&result, "estimatedNonCompactableTokens")?,
            ),
            ("pressureBackoff", js.get(&result, "backoffReason")?),
        ])?;
        self.host.api(
            "appendCheckpoint",
            &[self.get("history")?, self.get("checkpoint")?, options],
        )
    }

    pub(super) async fn completed(&self, job: &Scope<J>, result: J::Value) -> JsResult<J> {
        let js = self.host.js;
        let event = js.object()?;
        js.copy_except(&event, &self.attach_usage(result)?, &["provider", "model"])?;
        js.set(&event, "type", &js.string("compaction-end"))?;
        js.set(&event, "status", &js.string("completed"))?;
        self.observe(job, event).await
    }

    pub(super) async fn failure(&self, job: &Scope<J>, payload: &J::Value) -> JsResult<J> {
        let js = self.host.js;
        let fault = js.get(payload, "0")?;
        let total = js.get(payload, "1")?;
        let caught = if js.is_undefined(&js.get(&fault, "handle")?) {
            js.new_instance("Error", &[js.get(&fault, "message")?])?
        } else {
            self.get("thrown")?
        };
        let failure = self.deadline_error(caught)?;
        let message = self.host.api("errorMessage", std::slice::from_ref(&failure))?;
        if let Err(error) = self.append_failure(message.clone()) {
            js.caught(error)?;
        }
        let event = js.record(&[
            ("type", js.string("compaction-end")),
            ("compactionId", self.get("id")?),
            ("trigger", self.get("trigger")?),
            ("status", js.string("failed")),
            ("shadowedSeqs", js.array(&[])?),
            ("estimatedTokensBefore", total.clone()),
            ("estimatedTokensAfter", total),
            ("error", message),
        ])?;
        self.observe(job, event).await?;
        Err(js.throw(failure))
    }

    fn deadline_error(&self, error: J::Value) -> JsResult<J> {
        let js = self.host.js;
        if crate::run_engine::agent::CompactionDecision::local_timeout(
            js.truthy(&js.get(&self.get("deadline")?, "aborted")?),
            || Ok::<_, J::Error>(js.truthy(&js.get(&self.get("caller")?, "aborted")?)),
            |code| {
                Ok(js.equal(
                    &self.host.api("errorCode", std::slice::from_ref(&error))?,
                    &js.string(code),
                ))
            },
        )? {
            let timeout = js.get(&self.host.policy()?, "summaryTimeoutMs")?;
            return crate::js_glue::compaction_errors::model_timeout_error(js, timeout, error);
        }
        Ok(error)
    }

    fn append_failure(&self, message: J::Value) -> JsResult<J> {
        let js = self.host.js;
        let event = js.record(&[
            ("kind", js.string("compaction-end")),
            ("compactionId", self.get("id")?),
            ("status", js.string("failed")),
            ("at", now(js)?),
            ("error", message),
        ])?;
        js.call(&self.get("history")?, "append", &[event])
    }

    pub(super) async fn post(&self, job: &Scope<J>, result: &J::Value) -> JsResult<J> {
        let js = self.host.js;
        let scope = self.get("scope")?;
        if !js.is_undefined(&scope) {
            let payload = js.record(&[
                ("trigger", self.get("trigger")?),
                ("summary", js.get(result, "summary")?),
            ])?;
            job.wait_result(js.call(
                &scope,
                "fire",
                &[js.string("PostCompact"), payload, self.get("signal")?],
            ))
            .await?;
            js.call(&scope, "assertRunning", &[])?;
        }
        Ok(js.undefined())
    }

    fn attach_usage(&self, result: J::Value) -> JsResult<J> {
        let usage = self.get("usage")?;
        if self.host.js.is_undefined(&usage) {
            return Ok(result);
        }
        overlay(self.host.js, result, &[("usage", usage)])
    }

    pub(super) fn freeze_result(&self, result: J::Value) -> JsResult<J> {
        let js = self.host.js;
        let copy = overlay(js, result.clone(), &[])?;
        js.set(&copy, "shadowedSeqs", &freeze(js, js.get(&result, "shadowedSeqs")?)?)?;
        freeze(js, self.attach_usage(copy)?)
    }
}

fn now<J: Js>(js: J) -> JsResult<J> {
    js.call(&js.new_instance("Date", &[])?, "toISOString", &[])
}

fn freeze<J: Js>(js: J, value: J::Value) -> JsResult<J> {
    js.call(&js.global_value("Object")?, "freeze", &[value])
}
