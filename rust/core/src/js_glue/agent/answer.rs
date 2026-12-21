mod messages;

use super::{Js, JsResult, overlay};
use crate::{
    agent_mode::answer::{AnswerDirective, AnswerFact, AnswerPhase, answer_directive},
    js_glue::promise::{Scope, promise},
};

pub(super) fn dispatch<J: Js>(js: J, method: &str, args: &J::Value, hooks: J::Value) -> JsResult<J> {
    let state = js.get(args, "0")?;
    match method {
        "answerCut" => Answer { js, state, hooks }.cut(),
        "answerRestore" => Answer { js, state, hooks }.restore_terminal(args),
        _ => {
            let emit = js.function(move |[state, hooks, event]| {
                let answer = Answer { js, state, hooks };
                if answer.kind(&event, "text-delta")? && !answer.truth("markerCandidate")? && !answer.held()? {
                    return js.call_static(&answer.state, "emit", &[event]);
                }
                promise(js, |scope| answer.event(scope, event))
            })?;
            js.call(&emit, "bind", &[js.undefined(), state, hooks])
        }
    }
}

struct Answer<J: Js> {
    js: J,
    state: J::Value,
    hooks: J::Value,
}

type Outcome<J> = JsResult<J, bool>;

impl<J: Js> Answer<J> {
    fn get(&self, name: &str) -> JsResult<J> {
        self.js.get(&self.state, name)
    }

    fn set(&self, name: &str, value: J::Value) -> JsResult<J, ()> {
        self.js.set(&self.state, name, &value)
    }

    fn truth(&self, name: &str) -> Outcome<J> {
        Ok(self.js.truthy(&self.get(name)?))
    }

    fn deep(&self) -> JsResult<J> {
        self.get("deepState")
    }

    fn history(&self) -> JsResult<J> {
        self.js.get(&self.get("options")?, "history")
    }

    fn kind(&self, value: &J::Value, name: &str) -> Outcome<J> {
        Ok(self.js.equal(&self.js.get(value, "type")?, &self.js.string(name)))
    }

    fn marker(&self, text: J::Value, test: u32) -> Outcome<J> {
        let js = self.js;
        Ok(js.truthy(&js.call(&self.hooks, "matches", &[text, js.number(f64::from(test))])?))
    }

    fn strip(&self, text: J::Value, trim: bool) -> JsResult<J> {
        self.js.call(&self.hooks, "strip", &[text, self.js.boolean(trim)])
    }

    async fn emit(&self, scope: &Scope<J>, event: J::Value) -> JsResult<J> {
        scope.wait_result(self.js.call(&self.state, "emit", &[event])).await
    }

    async fn flush(&self, scope: &Scope<J>, drop_text: bool) -> JsResult<J, ()> {
        scope
            .wait_result(
                self.js
                    .call(&self.state, if drop_text { "dropHeldText" } else { "flushHeld" }, &[]),
            )
            .await?;
        Ok(())
    }

    fn held(&self) -> Outcome<J> {
        let held = self.get("heldEvents")?;
        Ok(self
            .js
            .numeric(&self.js.get(&held, "length")?)
            .is_some_and(|length| length > 0.0))
    }

    fn hold(&self, event: J::Value) -> JsResult<J, ()> {
        self.js.call(&self.get("heldEvents")?, "push", &[event])?;
        Ok(())
    }

    async fn event(self, scope: Scope<J>, event: J::Value) -> JsResult<J> {
        let js = self.js;
        let kind = js.text(&js.get(&event, "type")?).unwrap_or_default();
        if self.prelude(&scope, &event, &kind).await? {
            return Ok(js.undefined());
        }
        if kind == "step-start" {
            self.reset(&scope).await?;
        }
        if self.truth("markerCandidate")? && matches!(kind.as_str(), "text-delta" | "text-end") {
            self.hold_text(&scope, event, kind == "text-end").await?;
            return Ok(js.undefined());
        }
        let handled = if self.truth("markerCandidate")? && kind == "assistant-message" {
            self.marker_message(&scope, &event).await?
        } else {
            self.handle_held(&scope, &event, &kind).await?
        };
        if handled || kind == "assistant-message" && self.ordinary_message(&scope, &event).await? {
            return Ok(js.undefined());
        }
        if kind == "assistant-text" {
            let text = self.strip(js.get(&event, "text")?, false)?;
            return self.emit(&scope, overlay(js, event, &[("text", text)])?).await;
        }
        self.emit(&scope, event).await
    }

    async fn prelude(&self, scope: &Scope<J>, event: &J::Value, kind: &str) -> Outcome<J> {
        let js = self.js;
        let sanitized = self.get("sanitized")?;
        if !js.is_undefined(&sanitized)
            && matches!(kind, "assistant-text" | "assistant-reasoning")
            && js.equal(&js.get(event, "messageId")?, &js.get(&sanitized, "from")?)
        {
            let message = js.get(&sanitized, "message")?;
            let mut fields = vec![("messageId", js.get(&message, "id")?)];
            if kind == "assistant-text" {
                fields.push(("text", self.strip(js.get(event, "text")?, false)?));
            }
            self.emit(scope, overlay(js, event.clone(), &fields)?).await?;
            return Ok(true);
        }
        let orphan = self.get("orphan")?;
        if !js.is_undefined(&orphan) && kind == "assistant-text" && js.equal(&js.get(event, "messageId")?, &orphan) {
            return Ok(true);
        }
        self.forward_kept(scope, event, kind).await
    }

    async fn forward_kept(&self, scope: &Scope<J>, event: &J::Value, kind: &str) -> Outcome<J> {
        let js = self.js;
        let kept = self.get("kept")?;
        if js.is_undefined(&kept)
            || !matches!(kind, "assistant-text" | "assistant-reasoning")
            || !js.equal(&js.get(event, "messageId")?, &js.get(&kept, "from")?)
        {
            return Ok(false);
        }
        let mut fields = Vec::new();
        if kind == "assistant-text" {
            if self.truth("keptTextEmitted")? {
                return Ok(true);
            }
            self.set("keptTextEmitted", js.boolean(true))?;
            let message = js.get(&kept, "message")?;
            let content = js.get(&message, "content")?;
            let matcher = js.function(move |[block, _, _]| {
                Ok(js.boolean(js.equal(&js.get(&block, "type")?, &js.string("text"))))
            })?;
            let block = js.call(&content, "find", &[matcher])?;
            let text = if js.equal(&js.opt_get(&block, "type")?, &js.string("text")) {
                js.get(&block, "text")?
            } else {
                js.get(event, "text")?
            };
            fields.push(("text", text));
        }
        fields.push(("messageId", js.get(&js.get(&kept, "message")?, "id")?));
        self.emit(scope, overlay(js, event.clone(), &fields)?).await?;
        Ok(true)
    }

    async fn reset(&self, scope: &Scope<J>) -> JsResult<J, ()> {
        let js = self.js;
        self.set(
            "lastRequestSeq",
            js.get(&js.call(&self.history()?, "entries", &[])?, "length")?,
        )?;
        for key in ["kept", "sanitized", "orphan"] {
            self.set(key, js.undefined())?;
        }
        for key in ["keptRestored", "keptTextEmitted"] {
            self.set(key, js.boolean(false))?;
        }
        for key in ["markerCut", "markerReply"] {
            js.set(&self.deep()?, key, &js.boolean(false))?;
        }
        self.flush(scope, false).await?;
        js.call(&self.hooks, "invalidate", &[self.deep()?, self.history()?])?;
        self.set("markerCandidate", js.boolean(true))?;
        self.set("candidateText", js.string(""))?;
        js.call(&self.get("candidateBlocks")?, "clear", &[])?;
        Ok(())
    }

    async fn hold_text(&self, scope: &Scope<J>, event: J::Value, end: bool) -> JsResult<J, ()> {
        let js = self.js;
        let blocks = self.get("candidateBlocks")?;
        let index = js.get(&event, "index")?;
        let text = if end {
            js.get(&event, "text")?
        } else {
            let previous = js.call(&blocks, "get", std::slice::from_ref(&index))?;
            let previous = if js.nullish(&previous) { js.string("") } else { previous };
            js.call(&previous, "concat", &[js.get(&event, "text")?])?
        };
        js.call(&blocks, "set", &[index, text])?;
        let values = js.call(&blocks, "values", &[])?;
        let values = js.call(&js.global_value("Array")?, "from", &[values])?;
        let combined = js.call(&values, "join", &[js.string("")])?;
        self.set("candidateText", combined)?;
        self.hold(event.clone())?;
        if !self.marker(self.get("candidateText")?, 3)? {
            self.set("markerCandidate", js.boolean(false))?;
            return self.flush(scope, false).await;
        }
        if end && js.truthy(&js.get(&event, "incomplete")?) {
            js.set(&self.deep()?, "markerCut", &js.boolean(true))?;
        }
        Ok(())
    }

    async fn handle_held(&self, scope: &Scope<J>, event: &J::Value, kind: &str) -> Outcome<J> {
        if !self.held()? {
            return Ok(false);
        }
        let js = self.js;
        let action = self.decide(AnswerPhase::Held, |fact| match fact {
            AnswerFact::TurnEnd => Ok(kind == "turn-end"),
            AnswerFact::ToolCall => Ok(kind == "tool-call"),
            AnswerFact::Candidate => self.truth("markerCandidate"),
            AnswerFact::Prefix => self.marker(self.get("candidateText")?, 0),
            _ => Err(js.error("RangeError", "unknown agent answer fact")),
        })?;
        match action {
            AnswerDirective::Drop | AnswerDirective::Flush => {
                self.set("markerCandidate", js.boolean(false))?;
                let drop_text = action == AnswerDirective::Drop;
                if drop_text {
                    js.set(&self.deep()?, "markerCut", &js.boolean(true))?;
                }
                self.flush(scope, drop_text).await?;
                Ok(false)
            }
            _ => {
                self.hold(event.clone())?;
                Ok(true)
            }
        }
    }

    fn cut(&self) -> JsResult<J> {
        let js = self.js;
        let action = self.decide(AnswerPhase::TerminalCut, |fact| match fact {
            AnswerFact::Candidate => self.truth("markerCandidate"),
            AnswerFact::HasHeld => self.held(),
            AnswerFact::Prefix => self.marker(self.get("candidateText")?, 0),
            _ => Err(js.error("RangeError", "unknown agent answer fact")),
        })?;
        Ok(js.boolean(action == AnswerDirective::MarkCut))
    }

    fn restore_terminal(&self, args: &J::Value) -> JsResult<J> {
        let js = self.js;
        let action = self.decide(AnswerPhase::TerminalRestore, |fact| match fact {
            AnswerFact::TerminalChanged => Ok(!js.equal(&js.get(args, "1")?, &js.get(&js.get(args, "2")?, "outcome")?)),
            AnswerFact::HasDraft => Ok(!js.is_undefined(&js.get(&js.get(args, "3")?, "draftAnswer")?)),
            AnswerFact::KeptRestored => self.truth("keptRestored"),
            _ => Err(js.error("RangeError", "unknown agent answer fact")),
        })?;
        Ok(js.boolean(action == AnswerDirective::Restore))
    }

    fn decide(
        &self,
        phase: AnswerPhase,
        mut read: impl FnMut(AnswerFact) -> Outcome<J>,
    ) -> JsResult<J, AnswerDirective> {
        answer_directive(phase, |fact| read(fact).map(|value| f64::from(u8::from(value))))
    }
}
