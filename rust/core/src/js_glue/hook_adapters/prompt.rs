use super::{Hooks, Js, JsResult, at, is, text};
use crate::js_glue::promise::{Scope, promise};

impl<J: Js> Hooks<J> {
    pub(super) fn append(&self, history: &J::Value, message: J::Value, surface: J::Value) -> JsResult<J> {
        let js = self.js;
        let row = js.call(
            history,
            "append",
            &[
                js.record(&[("kind", js.string("user")), ("message", message)])?,
                surface,
            ],
        )?;
        let event = js.get(&row, "event")?;
        if is(js, &event, "kind", "user")? {
            self.mark(history, js.get(&event, "message")?)?;
        }
        Ok(js.undefined())
    }

    fn mark(&self, history: &J::Value, message: J::Value) -> JsResult<J> {
        let js = self.js;
        let mut known = self.map("inspected", "get", std::slice::from_ref(history))?;
        if js.is_undefined(&known) {
            known = js.new_instance("WeakSet", &[])?;
            self.map("inspected", "set", &[history.clone(), known.clone()])?;
        }
        js.call(&known, "add", &[message])?;
        Ok(js.undefined())
    }

    pub(super) fn pending(&self, history: &J::Value) -> JsResult<J, Vec<J::Value>> {
        let js = self.js;
        let surface = js.call(history, "surface", &[])?;
        let bound = surface.clone();
        let history = history.clone();
        let hooks = self.clone();
        let positions = self.policy("hookPendingPrompts", js.get(&surface, "length")?, move |kind, index| {
            let message = js.get(&at(js, &bound, &index)?, "message")?;
            if js.equal(&kind, &js.string("answer")) {
                return Ok(js.boolean(is(js, &message, "role", "assistant")?));
            }
            if !is(js, &message, "role", "user")? || !is(js, &js.get(&message, "source")?, "kind", "user")? {
                return Ok(js.boolean(false));
            }
            let known = hooks.map("inspected", "get", std::slice::from_ref(&history))?;
            Ok(js.boolean(!js.truthy(&js.opt_call(&known, "has", &[message])?)))
        })?;
        js.elements(&positions)?
            .iter()
            .map(|index| at(js, &surface, index))
            .collect()
    }

    pub(super) fn submit(&self, message: J::Value, signal: J::Value) -> JsResult<J> {
        let hooks = self.clone();
        promise(self.js, |job| async move { hooks.rewrite(&job, message, signal).await })
    }

    async fn rewrite(&self, job: &Scope<J>, message: J::Value, signal: J::Value) -> JsResult<J> {
        let js = self.js;
        let signal = self.signal(signal)?;
        let payload = js.record(&[("prompt", text(js, &message)?), ("message", message.clone())])?;
        let output = job
            .wait_result(self.fire("UserPromptSubmit", payload, (signal.clone(), js.undefined())))
            .await?;
        js.call(&signal, "throwIfAborted", &[])?;
        self.assert_running()?;
        let input = super::decision(js, &output)?;
        let prompt = js.get(&output, "updatedPrompt")?;
        js.set(&input, "updatedPrompt", &prompt)?;
        let hooks = self.clone();
        let original = message.clone();
        let indexes = self.policy("hookPromptRewrite", input, move |kind, value| {
            if js.equal(&kind, &js.string("block")) {
                return hooks.stopped(value);
            }
            let content = js.get(&original, "content")?;
            if js.equal(&kind, &js.string("count")) {
                return js.get(&content, "length");
            }
            Ok(js.boolean(is(js, &at(js, &content, &value)?, "type", "text")?))
        })?;
        if js.nullish(&indexes) {
            return Ok(message);
        }
        let content = js
            .elements(&indexes)?
            .iter()
            .map(|index| {
                if js.nullish(index) {
                    js.record(&[("type", js.string("text")), ("text", prompt.clone())])
                } else {
                    at(js, &js.get(&message, "content")?, index)
                }
            })
            .collect::<JsResult<J, Vec<_>>>()?;
        self.api(
            "createUserMessage",
            &[js.record(&[
                ("source", js.get(&message, "source")?),
                ("content", js.array(&content)?),
            ])?],
        )
    }

    pub(super) fn inspect(&self, history: J::Value, signal: J::Value) -> JsResult<J> {
        let hooks = self.clone();
        let js = self.js;
        promise(js, |job| async move {
            let state = js.record(&[("history", history), ("signal", hooks.signal(signal)?)])?;
            let effects = hooks.effects(
                state,
                &["registered", "count", "submit", "mark", "replace"],
                Self::inspect_effect,
            )?;
            job.wait_result(hooks.task("hookAdapterInspect", js.object()?, effects))
                .await?;
            Ok(js.undefined())
        })
    }

    fn inspect_effect(&self, state: J::Value, name: &str, index: J::Value) -> JsResult<J> {
        let js = self.js;
        let history = js.get(&state, "history")?;
        if name == "registered" {
            let registry = js.get(&self.scope, "registry")?;
            let rows = js.call(&registry, "registrations", &[js.string("UserPromptSubmit")])?;
            return Ok(js.boolean(!js.equal(&js.get(&rows, "length")?, &js.number(0.0))));
        }
        if name == "count" {
            let rows = js.array(&self.pending(&history)?)?;
            js.set(&state, "rows", &rows)?;
            return js.get(&rows, "length");
        }
        let row = at(js, &js.get(&state, "rows")?, &index)?;
        match name {
            "mark" => self.mark(&history, js.get(&row, "message")?),
            "replace" => {
                let seq = js.get(&row, "seq")?;
                let surface = js.record(&[("op", js.string("replace")), ("from", seq.clone()), ("to", seq)])?;
                self.append(&history, js.get(&state, "rewritten")?, surface)
            }
            _ => {
                let hooks = self.clone();
                promise(js, |job| async move {
                    let message = js.get(&row, "message")?;
                    let rewritten = hooks.rewrite(&job, message.clone(), js.get(&state, "signal")?).await?;
                    js.set(&state, "rewritten", &rewritten)?;
                    Ok(js.boolean(!js.equal(&rewritten, &message)))
                })
            }
        }
    }
}
