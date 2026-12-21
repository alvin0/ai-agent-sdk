use super::{Answer, AnswerDirective, AnswerFact, AnswerPhase, Js, JsResult, Outcome, Scope, overlay};

impl<J: Js> Answer<J> {
    pub(super) async fn marker_message(&self, scope: &Scope<J>, event: &J::Value) -> Outcome<J> {
        let js = self.js;
        let message = js.get(event, "message")?;
        let only = js.call(&self.hooks, "soleText", &[js.get(&message, "content")?])?;
        let action = self.decide(AnswerPhase::Message, |fact| match fact {
            AnswerFact::HasOnlyText => Ok(!js.is_undefined(&only)),
            AnswerFact::Exact => self.marker(only.clone(), 1),
            AnswerFact::Cut => Ok(js.truthy(&js.get(&self.deep()?, "markerCut")?)),
            AnswerFact::Prefix => self.marker(only.clone(), 0),
            AnswerFact::StopCandidate => {
                self.set("markerCandidate", js.boolean(false))?;
                Ok(false)
            }
            AnswerFact::Embedded => Ok(!js.is_undefined(&only) && self.marker(only.clone(), 2)?),
            _ => Err(js.error("RangeError", "unknown agent answer fact")),
        })?;
        match action {
            AnswerDirective::KeepBare => self.keep_bare(scope, event, message).await,
            AnswerDirective::KeepEmbedded => self.keep_embedded(scope, event, only).await,
            _ => {
                js.set(&self.deep()?, "markerCut", &js.boolean(false))?;
                self.flush(scope, false).await?;
                Ok(false)
            }
        }
    }

    async fn keep_bare(&self, scope: &Scope<J>, event: &J::Value, message: J::Value) -> Outcome<J> {
        let js = self.js;
        let draft = js.get(&self.deep()?, "draftAnswer")?;
        js.set(&self.deep()?, "markerReply", &js.boolean(true))?;
        let answer = if js.nullish(&draft) {
            js.string("")
        } else {
            draft.clone()
        };
        js.set(&self.deep()?, "resolvedMarkerAnswer", &answer)?;
        let from = js.get(&message, "id")?;
        let replacement = js.call(&self.hooks, "keptMessage", &[answer, js.get(&message, "content")?])?;
        self.kept("kept", from.clone(), replacement.clone())?;
        js.call(
            &self.hooks,
            "restore",
            &[self.history()?, replacement, js.get(&self.deep()?, "markerCut")?],
        )?;
        self.set("keptRestored", js.boolean(true))?;
        if js.is_undefined(&draft) {
            self.set("orphan", from)?;
        }
        self.flush(scope, true).await?;
        let draft_from = self.get("draftMessageId")?;
        if !js.is_undefined(&draft_from) {
            self.replacement(scope, draft_from, self.kept_message()?).await?;
        }
        self.emit(scope, overlay(js, event.clone(), &[("message", self.kept_message()?)])?)
            .await?;
        Ok(true)
    }

    async fn keep_embedded(&self, scope: &Scope<J>, event: &J::Value, only: J::Value) -> Outcome<J> {
        let js = self.js;
        let answer = self.strip(only, true)?;
        js.set(&self.deep()?, "resolvedMarkerAnswer", &answer)?;
        let message = js.get(event, "message")?;
        let replacement = js.call(
            &self.hooks,
            "keptMessage",
            &[answer.clone(), js.get(&message, "content")?],
        )?;
        js.call(&self.hooks, "restore", &[self.history()?, replacement.clone()])?;
        self.kept("kept", js.get(&message, "id")?, replacement.clone())?;
        let first = self.first_held("text-end")?;
        let first = if js.nullish(&first) {
            self.first_held("text-delta")?
        } else {
            first
        };
        self.flush(scope, true).await?;
        if !js.nullish(&first) && (self.kind(&first, "text-end")? || self.kind(&first, "text-delta")?) {
            for kind in ["text-delta", "text-end"] {
                let projection = js.record(&[
                    ("type", js.string(kind)),
                    ("trace", js.get(&first, "trace")?),
                    ("index", js.get(&first, "index")?),
                    ("phase", js.string("final-answer")),
                    ("text", answer.clone()),
                ])?;
                self.emit(scope, projection).await?;
            }
        }
        self.emit(scope, overlay(js, event.clone(), &[("message", replacement)])?)
            .await?;
        Ok(true)
    }

    fn first_held(&self, kind: &'static str) -> JsResult<J> {
        let js = self.js;
        let callback =
            js.function(move |[held, _, _]| Ok(js.boolean(js.equal(&js.get(&held, "type")?, &js.string(kind)))))?;
        js.call(&self.get("heldEvents")?, "find", &[callback])
    }

    pub(super) async fn ordinary_message(&self, scope: &Scope<J>, event: &J::Value) -> Outcome<J> {
        let js = self.js;
        if !js.is_undefined(&self.get("kept")?) {
            return Ok(false);
        }
        let message = js.get(event, "message")?;
        let combined = all_text(js, &js.get(&message, "content")?)?;
        let reflect = js.global_value("Reflect")?;
        let deleted = js.call(
            &reflect,
            "deleteProperty",
            &[self.deep()?, js.string("resolvedMarkerAnswer")],
        )?;
        if !js.truthy(&deleted) {
            return Err(js.error("TypeError", "Cannot delete resolvedMarkerAnswer"));
        }
        let action = self.decide(AnswerPhase::Ordinary, |fact| match fact {
            AnswerFact::Embedded => self.marker(combined.clone(), 2),
            AnswerFact::Deep => self.truth("deep"),
            AnswerFact::HasToolCalls => has_calls(js, &js.get(&message, "content")?),
            AnswerFact::HasText => Ok(!js.equal(&js.call(&combined, "trim", &[])?, &js.string(""))),
            _ => Err(js.error("RangeError", "unknown agent answer fact")),
        })?;
        if action == AnswerDirective::Sanitize {
            return self.sanitize(scope, event, &message).await;
        }
        if action == AnswerDirective::Draft {
            if !js.is_undefined(&js.get(&self.deep()?, "completion")?) && !js.is_undefined(&self.get("draftMessageId")?)
            {
                self.replacement(scope, self.get("draftMessageId")?, message.clone())
                    .await?;
            }
            self.set("draftMessageId", js.get(&message, "id")?)?;
        }
        Ok(false)
    }

    async fn sanitize(&self, scope: &Scope<J>, event: &J::Value, message: &J::Value) -> Outcome<J> {
        let js = self.js;
        let source = js.get(message, "source")?;
        let hooks = self.hooks.clone();
        let map = js.function(move |[block, _, _]| {
            if !js.equal(&js.get(&block, "type")?, &js.string("text")) {
                return Ok(block);
            }
            let text = js.call(&hooks, "strip", &[js.get(&block, "text")?])?;
            overlay(js, block, &[("text", text)])
        })?;
        let content = js.call(&js.get(message, "content")?, "map", &[map])?;
        let input = js.record(&[
            ("role", js.string("assistant")),
            ("source", source),
            ("content", content),
        ])?;
        let replacement = js.call(&self.hooks, "createMessage", &[input])?;
        js.call(&self.hooks, "restore", &[self.history()?, replacement.clone()])?;
        self.kept("sanitized", js.get(message, "id")?, replacement.clone())?;
        self.emit(scope, overlay(js, event.clone(), &[("message", replacement)])?)
            .await?;
        Ok(true)
    }

    fn kept(&self, field: &str, from: J::Value, message: J::Value) -> JsResult<J, ()> {
        self.set(field, self.js.record(&[("from", from), ("message", message)])?)
    }

    fn kept_message(&self) -> JsResult<J> {
        self.js.get(&self.get("kept")?, "message")
    }

    async fn replacement(&self, scope: &Scope<J>, from: J::Value, message: J::Value) -> JsResult<J> {
        let js = self.js;
        self.emit(
            scope,
            js.record(&[
                ("type", js.string("assistant-replacement")),
                ("fromMessageId", from),
                ("message", message),
            ])?,
        )
        .await
    }
}

fn all_text<J: Js>(js: J, content: &J::Value) -> JsResult<J> {
    let flat = js.function(move |[block, _, _]| {
        if js.equal(&js.get(&block, "type")?, &js.string("text")) {
            js.array(&[js.get(&block, "text")?])
        } else {
            js.array(&[])
        }
    })?;
    let texts = js.call(content, "flatMap", &[flat])?;
    js.call(&texts, "join", &[js.string("")])
}

fn has_calls<J: Js>(js: J, content: &J::Value) -> Outcome<J> {
    let some =
        js.function(move |[block, _, _]| Ok(js.boolean(js.equal(&js.get(&block, "type")?, &js.string("tool-call")))))?;
    Ok(js.truthy(&js.call(content, "some", &[some])?))
}
