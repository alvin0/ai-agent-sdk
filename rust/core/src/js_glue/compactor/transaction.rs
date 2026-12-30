mod result;

use super::{Compactor, Js, JsResult};
use crate::js_glue::{
    callback::{CallbackScope, bind_callback},
    promise::{Scope, promise},
};
use crate::run_engine::agent::CompactionDecision;

#[derive(Clone)]
struct Transaction<J: Js> {
    host: Compactor<J>,
    state: J::Value,
}

impl<J: Js> Compactor<J> {
    pub(super) async fn transact(&self, job: &Scope<J>, state: J::Value) -> JsResult<J> {
        let js = self.js;
        let txn = Transaction {
            host: self.clone(),
            state,
        };
        let effects = js.object()?;
        let mut lifetime = CallbackScope::new(js);
        for name in [
            "surface",
            "measure",
            "measurePruned",
            "budget",
            "pre",
            "prune",
            "lastTokens",
            "select",
            "start",
            "observe",
            "summary",
            "checkpoint",
            "commit",
            "completed",
            "failure",
            "post",
        ] {
            let txn = txn.clone();
            let effect = lifetime.function(move |[raw, _, _]| txn.effect(name, raw))?;
            js.set(&effects, name, &effect)?;
        }
        let input = js.record(&[("trigger", txn.get("trigger")?)])?;
        let result = job
            .wait_result(self.task("compactorRun", input, (effects, txn.get("signal")?)))
            .await;
        drop(lifetime);
        let result = result?;
        if js.nullish(&result) {
            return Ok(js.null());
        }
        txn.freeze_result(result)
    }
}

impl<J: Js> Transaction<J> {
    fn get(&self, key: &str) -> JsResult<J> {
        self.host.js.get(&self.state, key)
    }

    fn set(&self, key: &str, value: J::Value) -> JsResult<J> {
        self.host.js.set(&self.state, key, &value)?;
        Ok(self.host.js.undefined())
    }

    fn effect(&self, name: &'static str, value: J::Value) -> JsResult<J> {
        let js = self.host.js;
        let txn = self.clone();
        promise(js, |job| async move {
            let result = txn.effect_result(&job, name, value).await;
            match result {
                Ok(value) => Ok(value),
                Err(error) => {
                    let thrown = js.caught(error)?;
                    txn.set("thrown", thrown.clone())?;
                    Err(js.throw(thrown))
                }
            }
        })
    }

    async fn effect_result(&self, job: &Scope<J>, name: &str, value: J::Value) -> JsResult<J> {
        let js = self.host.js;
        match name {
            "surface" => self.surface(),
            "measure" => {
                let input = self.host.input()?;
                self.set("tools", js.call(&input, "tools", &[])?)?;
                self.set("system", js.call(&input, "system", &[])?)?;
                self.measure(self.get("raw")?)
            }
            "measurePruned" => self.measure(js.call(&self.get("history")?, "surface", &[])?),
            "budget" => {
                let signal = self.get("signal")?;
                let budget = self.host.budget(job, value, &signal).await?;
                js.call(&signal, "throwIfAborted", &[])?;
                Ok(budget)
            }
            "pre" => self.pre(job).await,
            "prune" => self.host.api(
                "pruneToolResults",
                &[self.get("history")?, self.get("raw")?, self.get("maxToolResultChars")?],
            ),
            "lastTokens" => {
                let last = js.call(&self.get("surface")?, "at", &[js.number(-1.0)])?;
                self.host.api("estimateMessageTokens", &[js.opt_get(&last, "message")?])
            }
            "select" => self.select(value),
            "start" => self.start(),
            "observe" => self.observe(job, value).await,
            "summary" => self.summary(job).await,
            "checkpoint" => self.checkpoint(value),
            "commit" => self.commit(value),
            "completed" => self.completed(job, value).await,
            "failure" => self.failure(job, &value).await,
            "post" => self.post(job, &value).await,
            _ => Err(js.error("TypeError", "Unknown compaction transaction effect")),
        }
    }

    fn surface(&self) -> JsResult<J> {
        let js = self.host.js;
        let history = js.call(&self.host.input()?, "history", &[])?;
        self.set("history", history.clone())?;
        let raw = js.call(&history, "surface", &[])?;
        self.set("raw", raw.clone())?;
        js.get(&raw, "length")
    }

    fn measure(&self, nodes: J::Value) -> JsResult<J> {
        let js = self.host.js;
        let pinned = js.opt_call(&self.host.input()?, "pinnedMessages", &[])?;
        let pinned = if js.nullish(&pinned) { js.array(&[])? } else { pinned };
        let view = self
            .host
            .api("compactionModelView", &[self.get("history")?, nodes, pinned])?;
        let pinned = js.get(&view, "pinned")?;
        let surface = js.get(&view, "surface")?;
        self.set("pinned", pinned.clone())?;
        self.set("surface", surface.clone())?;
        let measured = self
            .host
            .api("measureContextWithEstimates", &[self.measure_input(&surface)?])?;
        let estimates = js.call(
            &js.get(&measured, "estimates")?,
            "subarray",
            &[js.get(&pinned, "length")?],
        )?;
        self.set("estimates", estimates)?;
        js.get(&measured, "total")
    }

    fn messages(&self, nodes: &J::Value) -> JsResult<J> {
        let js = self.host.js;
        let mut messages = js.elements(&self.get("pinned")?)?;
        for node in js.elements(nodes)? {
            messages.push(js.get(&node, "message")?);
        }
        js.array(&messages)
    }

    fn measure_input(&self, nodes: &J::Value) -> JsResult<J> {
        self.host.js.record(&[
            ("system", self.get("system")?),
            ("tools", self.get("tools")?),
            ("messages", self.messages(nodes)?),
        ])
    }

    async fn pre(&self, job: &Scope<J>) -> JsResult<J> {
        let js = self.host.js;
        let scope = js.opt_call(&self.host.input()?, "lifecycle", &[])?;
        self.set("scope", scope.clone())?;
        let signal = self.get("signal")?;
        let payload = js.record(&[("trigger", self.get("trigger")?)])?;
        let before = job
            .wait_result(js.opt_call(&scope, "fire", &[js.string("PreCompact"), payload, signal.clone()]))
            .await?;
        js.opt_call(&scope, "assertRunning", &[])?;
        js.call(&signal, "throwIfAborted", &[])?;
        self.set("instructions", js.opt_get(&before, "customInstructions")?)?;
        let decision = js.text(&js.opt_get(&before, "decision")?);
        let action = CompactionDecision::from_hook(decision.as_deref(), None);
        Ok(js.boolean(!matches!(action, CompactionDecision::Block)))
    }

    fn select(&self, retain: J::Value) -> JsResult<J> {
        let js = self.host.js;
        let surface = self.get("surface")?;
        let selected = self.host.api(
            "selectMeasuredCompactablePrefix",
            &[surface.clone(), retain, self.get("estimates")?],
        )?;
        self.set("selected", selected.clone())?;
        let rows = js.elements(&selected)?;
        if js.truthy(
            &self
                .host
                .api("isStoredHistorySurface", std::slice::from_ref(&surface))?,
        ) {
            for node in &rows {
                self.host.api("rememberDetachedMessage", &[js.get(node, "message")?])?;
            }
        }
        if rows.is_empty() {
            return Ok(js.null());
        }
        let seqs = rows
            .iter()
            .map(|node| js.get(node, "seq"))
            .collect::<JsResult<J, Vec<_>>>()?;
        let seqs = js.array(&seqs)?;
        let ids = js.new_instance("Set", std::slice::from_ref(&seqs))?;
        let filter = bind_callback(js, &ids, move |[ids, node, _]| {
            Ok(js.boolean(!js.truthy(&js.call(&ids, "has", &[js.get(&node, "seq")?])?)))
        })?;
        let kept = js.call(&surface, "filter", &[filter])?;
        let estimate = self.host.api("estimateContextTokens", &[self.measure_input(&kept)?])?;
        js.record(&[("shadowedSeqs", seqs), ("estimatedNonCompactableTokens", estimate)])
    }

    async fn observe(&self, job: &Scope<J>, event: J::Value) -> JsResult<J> {
        let js = self.host.js;
        let emit = self.get("emit")?;
        if js.is_undefined(&emit) {
            return Ok(js.undefined());
        }
        let data = js.record(&[("emit", emit), ("event", event)])?;
        let deliver = bind_callback(js, &data, move |[data, _, _]| {
            js.invoke(&js.get(&data, "emit")?, &js.undefined(), &[js.get(&data, "event")?])
        })?;
        let ready = js.call(&js.global_value("Promise")?, "resolve", &[])?;
        let pending = js.call(&ready, "then", &[deliver])?;
        job.wait_result(self.host.api(
            "waitForSettlement",
            &[pending, js.get(&self.host.policy()?, "teardownTimeoutMs")?],
        ))
        .await?;
        Ok(js.undefined())
    }

    async fn summary(&self, job: &Scope<J>) -> JsResult<J> {
        let js = self.host.js;
        let signal = self.get("signal")?;
        let options = js.record(&[
            ("signal", signal.clone()),
            ("customInstructions", self.get("instructions")?),
        ])?;
        let args = js.array(&[
            self.host.input()?,
            js.get(&self.host.state, "owner")?,
            self.messages(&self.get("selected")?)?,
            self.get("system")?,
            self.get("tools")?,
            options,
            js.get(&self.host.api, "compactionSummaryHooks")?,
        ])?;
        let summary = job
            .wait_result(super::super::compaction_summary::run(js, &args))
            .await?;
        js.call(&signal, "throwIfAborted", &[])?;
        self.set("usage", js.get(&summary, "usage")?)?;
        let portable = js.object()?;
        js.copy_except(&portable, &summary, &["usage"])?;
        Ok(portable)
    }
}
