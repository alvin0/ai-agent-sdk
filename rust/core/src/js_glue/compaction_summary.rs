use super::{
    Js, JsResult,
    agent::overlay,
    callback::CallbackScope,
    promise::{Scope, promise},
};
use crate::memory::summary_policy::{self, Ending};

pub(super) fn run<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let state = js.object()?;
    for (key, slot) in [
        ("input", "0"),
        ("owner", "1"),
        ("messages", "2"),
        ("system", "3"),
        ("tools", "4"),
        ("options", "5"),
        ("hooks", "6"),
    ] {
        js.set(&state, key, &js.get_static(args, slot)?)?;
    }
    let summary = Summary { js, state };
    promise(js, |scope| async move { summary.run(&scope).await })
}

#[derive(Clone)]
struct Summary<J: Js> {
    js: J,
    state: J::Value,
}

impl<J: Js> Summary<J> {
    fn get(&self, key: &'static str) -> JsResult<J> {
        self.js.get_static(&self.state, key)
    }

    fn set(&self, key: &'static str, value: J::Value) -> JsResult<J, ()> {
        self.js.set(&self.state, key, &value)
    }

    fn hook(&self, key: &'static str, args: &[J::Value]) -> JsResult<J> {
        self.js.call_static(&self.get("hooks")?, key, args)
    }

    fn accounting(&self, key: &'static str) -> JsResult<J> {
        self.js.opt_get_static(&self.get("accounting")?, key)
    }

    async fn run(&self, scope: &Scope<J>) -> JsResult<J> {
        let js = self.js;
        let options = self.get("options")?;
        self.set("signal", js.get_static(&options, "signal")?)?;
        self.set("custom", js.get_static(&options, "customInstructions")?)?;
        let input = self.get("input")?;
        let policy = js.get_static(&input, "policy")?;
        self.set("policy", policy.clone())?;
        self.set("registry", js.get_static(&input, "registry")?)?;
        let active = js.call_static(&input, "config", &[])?;
        for (key, option) in [("provider", "summarizationProvider"), ("model", "summarizationModel")] {
            let value = js.get_static(&policy, option)?;
            let chosen = summary_policy::target((!js.nullish(&value)).then_some(Ok(value)), || {
                js.get_static(&active, key)
            })?;
            self.set(key, chosen)?;
        }
        self.set("accounting", self.hook("compactionAccounting", &[self.get("owner")?])?)?;
        let mut lifetime = CallbackScope::new(js);
        let callbacks = self.callbacks(&mut lifetime)?;
        let pending = self.hook(
            "agentTask",
            &[
                js.string("compactionSummary"),
                policy,
                callbacks,
                self.get("signal")?,
                js.boolean(true),
            ],
        )?;
        let summary = scope.wait_result(Ok(pending)).await?;
        let output = js.record(&[
            ("summary", summary),
            ("provider", self.get("provider")?),
            ("model", self.get("model")?),
        ])?;
        let usage = js.get_static(&self.get("assembler")?, "usage")?;
        if !js.is_undefined(&usage) {
            js.define(&output, "usage", &usage)?;
        }
        Ok(output)
    }

    fn callbacks(&self, lifetime: &mut CallbackScope<J>) -> JsResult<J> {
        let js = self.js;
        let callbacks = js.object()?;
        for (name, effect) in [
            ("summary.usageStop", "usage"),
            ("summary.resolveModel", "resolve"),
            ("summary.prepareRequest", "prepare"),
            ("summary.open", "open"),
            ("summary.next", "next"),
            ("summary.push", "push"),
            ("summary.close", "close"),
            ("summary.account", "account"),
            ("summary.result", "result"),
        ] {
            let summary = self.clone();
            let invoke = lifetime.function(move |[value, _, _]| summary.effect(effect, value))?;
            js.set(&callbacks, name, &invoke)?;
        }
        Ok(callbacks)
    }

    fn effect(&self, name: &'static str, value: J::Value) -> JsResult<J> {
        let js = self.js;
        match name {
            "usage" => js.opt_get_static(&self.accounting("usageStop")?, "usageRequired"),
            "open" => {
                let handle = js.call_static(
                    &self.get("prepared")?,
                    "stream",
                    &[self.get("request")?, self.accounting("modelInvocation")?],
                )?;
                let symbol = js.get_static(&js.global_value("Symbol")?, "asyncIterator")?;
                let method = js.call_static(&js.global_value("Reflect")?, "get", &[handle.clone(), symbol])?;
                let iterator = js.invoke(&method, &handle, &[])?;
                self.set("handle", handle)?;
                self.set("iterator", iterator)?;
                Ok(js.undefined())
            }
            "push" => {
                let chunk = self.get("chunk")?;
                js.call_static(&self.get("assembler")?, "push", std::slice::from_ref(&chunk))?;
                Ok(js.boolean(js.equal(&js.get_static(&chunk, "type")?, &js.string("finish"))))
            }
            "result" => self.result(),
            _ => {
                let summary = self.clone();
                promise(
                    js,
                    |scope| async move { summary.wait_effect(&scope, name, value).await },
                )
            }
        }
    }

    async fn wait_effect(&self, scope: &Scope<J>, name: &str, value: J::Value) -> JsResult<J> {
        let js = self.js;
        match name {
            "resolve" => {
                let info = scope
                    .wait_result(js.call_static(
                        &self.get("registry")?,
                        "resolveModelInfo",
                        &[self.get("provider")?, self.get("model")?, self.get("signal")?],
                    ))
                    .await?;
                js.record(&[
                    ("maxOutputTokens", js.get_static(&info, "maxOutputTokens")?),
                    (
                        "contextWindow",
                        js.opt_get_static(&js.get_static(&info, "context")?, "contextWindow")?,
                    ),
                ])
            }
            "prepare" => self.prepare(scope, value).await,
            "next" => {
                let next = scope
                    .wait_result(js.call_static(&self.get("iterator")?, "next", &[]))
                    .await?;
                if js.equal(&js.get_static(&next, "done")?, &js.boolean(true)) {
                    return Ok(js.null());
                }
                let chunk = js.get_static(&next, "value")?;
                self.set("chunk", chunk.clone())?;
                super::compaction_errors::serialized_bytes(js, chunk)
            }
            "close" => {
                scope
                    .wait_result(js.opt_call(&self.get("iterator")?, "return", &[]))
                    .await?;
                Ok(js.undefined())
            }
            "account" => {
                let report = scope.wait_result(js.get_static(&self.get("handle")?, "report")).await?;
                let accounting = self.get("accounting")?;
                if js.nullish(&accounting) {
                    return Ok(js.undefined());
                }
                js.call_static(&accounting, "recordModelCall", &[report, self.get("request")?])
            }
            _ => Err(js.error("Error", "Unexpected compaction summary effect")),
        }
    }

    async fn prepare(&self, scope: &Scope<J>, tokens: J::Value) -> JsResult<J> {
        let js = self.js;
        let policy = self.get("policy")?;
        let config = js.record(&[("provider", self.get("provider")?), ("model", self.get("model")?)])?;
        if !js.is_undefined(&js.get_static(&policy, "summarizationEffort")?) {
            js.define(
                &config,
                "reasoningEffort",
                &js.get_static(&policy, "summarizationEffort")?,
            )?;
        }
        js.define(&config, "maxTokens", &tokens)?;
        let signal = self.get("signal")?;
        let prepared = scope
            .wait_result(js.call_static(
                &self.get("registry")?,
                "prepareCall",
                &[config, signal.clone(), self.accounting("modelInvocation")?],
            ))
            .await?;
        self.set("prepared", prepared.clone())?;
        js.call_static(&signal, "throwIfAborted", &[])?;
        let messages = self.replay(&policy)?;
        let assembler = js.construct(&js.get_static(&self.get("hooks")?, "BlockAssembler")?, &[])?;
        self.set("assembler", assembler)?;
        let payload = overlay(js, js.get_static(&prepared, "config")?, &[("messages", messages)])?;
        for key in ["system", "tools"] {
            let value = self.get(key)?;
            if !js.equal(&js.get_static(&value, "length")?, &js.number(0.0)) {
                js.set(&payload, key, &value)?;
            }
        }
        js.set(&payload, "toolChoice", &js.string(summary_policy::TOOL_CHOICE))?;
        self.set("request", overlay(js, payload.clone(), &[("signal", signal)])?)?;
        super::compaction_errors::serialized_bytes(js, payload)
    }

    fn replay(&self, policy: &J::Value) -> JsResult<J> {
        let js = self.js;
        let budget = self.hook(
            "createReplayCharacterBudget",
            &[js.get_static(policy, "maxSummaryRequestChars")?],
        )?;
        let normalized = self.hook("normalizeToolPairing", &[self.get("messages")?])?;
        let max = js.get_static(policy, "maxSummaryInputChars")?;
        let hooks = js.get_static(&self.get("hooks")?, "compactionContentHooks")?;
        let mut replay = Vec::new();
        for message in js.elements(&normalized)? {
            replay.push(super::compaction_windows::sanitize(
                js,
                message,
                (max.clone(), budget.clone()),
                hooks.clone(),
            )?);
        }
        let base = js.get_static(&self.get("hooks")?, "COMPACTION_INSTRUCTION")?;
        let custom = self.get("custom")?;
        let parts = summary_policy::handoff(base, js.truthy(&custom).then_some(custom), |s| js.string(s));
        let text = js.call_static(&js.string(""), "concat", &parts)?;
        let block = js.record(&[("type", js.string("text")), ("text", text)])?;
        let source = js.record(&[
            ("kind", js.string("app")),
            ("producer", js.string(summary_policy::PRODUCER)),
        ])?;
        replay.push(self.hook(
            "createUserMessage",
            &[js.record(&[("source", source), ("content", js.array(&[block])?)])?],
        )?);
        js.array(&replay)
    }

    fn result(&self) -> JsResult<J> {
        let js = self.js;
        let assembler = self.get("assembler")?;
        let finish = js.get_static(&assembler, "finish")?;
        let kind = js.get_static(&finish, "kind")?;
        let output = js.record(&[("kind", kind.clone())])?;
        if matches!(
            summary_policy::ending(&js.text(&kind).unwrap_or_default()),
            Ending::Failed
        ) {
            let failure = js.get_static(&finish, "failure")?;
            js.define(
                &output,
                "failure",
                &js.record(&[
                    ("message", js.get_static(&failure, "message")?),
                    ("code", js.get_static(&failure, "code")?),
                ])?,
            )?;
        } else {
            js.define(&output, "text", &summary_text(js, &assembler)?)?;
        }
        Ok(output)
    }
}

fn summary_text<J: Js>(js: J, assembler: &J::Value) -> JsResult<J> {
    let mut text = Vec::new();
    for block in js.elements(&js.call_static(assembler, "blocks", &[])?)? {
        if summary_policy::contributes(&js.text(&js.get_static(&block, "type")?).unwrap_or_default()) {
            text.push(js.get_static(&block, "text")?);
        }
    }
    js.array(&text)
}
