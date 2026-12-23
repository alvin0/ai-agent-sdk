use super::{Hooks, Js, JsResult, at, is, text};
use crate::js_glue::promise::{Scope, promise};

impl<J: Js> Hooks<J> {
    pub(super) fn append(&self, history: &J::Value, message: J::Value, surface: J::Value) -> JsResult<J> {
        let js = self.js;
        let row = js.call_static(
            history,
            "append",
            &[
                js.record_static(&[("kind", js.string("user")), ("message", message)])?,
                surface,
            ],
        )?;
        let event = js.get_static(&row, "event")?;
        if is(js, &event, "kind", "user")? {
            self.mark(history, js.get_static(&event, "message")?)?;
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
        js.call_static(&known, "add", &[message])?;
        Ok(js.undefined())
    }

    pub(super) fn pending(&self, history: &J::Value) -> JsResult<J, Vec<J::Value>> {
        let js = self.js;
        let surface = js.call_static(history, "surface", &[])?;
        let bound = surface.clone();
        let history = history.clone();
        let hooks = self.clone();
        let positions = self.policy(
            "hookPendingPrompts",
            js.get_static(&surface, "length")?,
            move |kind, index| {
                let message = js.get_static(&at(js, &bound, &index)?, "message")?;
                if js.equal(&kind, &js.string("answer")) {
                    return Ok(js.boolean(is(js, &message, "role", "assistant")?));
                }
                if !is(js, &message, "role", "user")? || !is(js, &js.get_static(&message, "source")?, "kind", "user")? {
                    return Ok(js.boolean(false));
                }
                let known = hooks.map("inspected", "get", std::slice::from_ref(&history))?;
                Ok(js.boolean(!js.truthy(&js.opt_call(&known, "has", &[message])?)))
            },
        )?;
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
        let payload = js.record_static(&[("prompt", text(js, &message)?), ("message", message.clone())])?;
        let output = job
            .wait_result(self.fire("UserPromptSubmit", payload, (signal.clone(), js.undefined())))
            .await?;
        js.call_static(&signal, "throwIfAborted", &[])?;
        self.assert_running()?;
        let input = super::decision(js, &output)?;
        let prompt = js.get_static(&output, "updatedPrompt")?;
        js.set_static(&input, "updatedPrompt", &prompt)?;
        let hooks = self.clone();
        let original = message.clone();
        let indexes = self.policy("hookPromptRewrite", input, move |kind, value| {
            if js.equal(&kind, &js.string("block")) {
                return hooks.stopped(value);
            }
            let content = js.get_static(&original, "content")?;
            if js.equal(&kind, &js.string("count")) {
                return js.get_static(&content, "length");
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
                    js.record_static(&[("type", js.string("text")), ("text", prompt.clone())])
                } else {
                    at(js, &js.get_static(&message, "content")?, index)
                }
            })
            .collect::<JsResult<J, Vec<_>>>()?;
        self.api(
            "createUserMessage",
            &[js.record_static(&[
                ("source", js.get_static(&message, "source")?),
                ("content", js.array(&content)?),
            ])?],
        )
    }

    pub(super) fn inspect(&self, history: J::Value, signal: J::Value) -> JsResult<J> {
        let hooks = self.clone();
        let js = self.js;
        promise(js, |job| async move {
            let state = js.record_static(&[("history", history), ("signal", hooks.signal(signal)?)])?;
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
        let history = js.get_static(&state, "history")?;
        if name == "registered" {
            let registry = js.get_static(&self.scope, "registry")?;
            let rows = js.call_static(&registry, "registrations", &[js.string("UserPromptSubmit")])?;
            return Ok(js.boolean(!js.equal(&js.get_static(&rows, "length")?, &js.number(0.0))));
        }
        if name == "count" {
            let rows = js.array(&self.pending(&history)?)?;
            js.set_static(&state, "rows", &rows)?;
            return js.get_static(&rows, "length");
        }
        let row = at(js, &js.get_static(&state, "rows")?, &index)?;
        match name {
            "mark" => self.mark(&history, js.get_static(&row, "message")?),
            "replace" => {
                let seq = js.get_static(&row, "seq")?;
                let surface = js.record_static(&[("op", js.string("replace")), ("from", seq.clone()), ("to", seq)])?;
                self.append(&history, js.get_static(&state, "rewritten")?, surface)
            }
            _ => {
                let hooks = self.clone();
                promise(js, |job| async move {
                    let message = js.get_static(&row, "message")?;
                    let rewritten = hooks
                        .rewrite(&job, message.clone(), js.get_static(&state, "signal")?)
                        .await?;
                    js.set_static(&state, "rewritten", &rewritten)?;
                    Ok(js.boolean(!js.equal(&rewritten, &message)))
                })
            }
        }
    }
}
