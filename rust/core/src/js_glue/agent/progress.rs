use super::{Js, JsResult};
use crate::{io::bridge::policy::Fault, mode};
use serde_json::{Value, json};

pub(super) fn process<J: Js>(js: J, event: J::Value, progress: J::Value, hooks: &J::Value) -> JsResult<J> {
    let kind = js.text(&js.get(&event, "type")?).unwrap_or_default();
    if !matches!(kind.as_str(), "step-start" | "step-end" | "tool-result") {
        return Ok(js.undefined());
    }
    let host = Progress {
        js,
        event,
        state: js.get(&progress, "state")?,
        tools: js.get(&progress, "tools")?,
        progress,
        hooks,
    };
    let mut thrown = None;
    let result = mode::progress(&json!(kind), &mut |effect, value| {
        host.effect(effect, &value).map_err(|error| {
            thrown = Some(error);
            Fault::new("Error", "Mode progress host callback failed")
        })
    });
    if let Some(error) = thrown {
        return Err(error);
    }
    result
        .map(|_| js.undefined())
        .map_err(|error| js.error("Error", &error.message))
}

struct Progress<'a, J: Js> {
    js: J,
    event: J::Value,
    progress: J::Value,
    state: J::Value,
    tools: J::Value,
    hooks: &'a J::Value,
}

impl<J: Js> Progress<'_, J> {
    fn name(&self) -> JsResult<J> {
        self.js.get(&self.js.get(&self.event, "call")?, "toolName")
    }

    fn result(&self, key: &str) -> JsResult<J> {
        self.js.get(&self.js.get(&self.event, "result")?, key)
    }

    fn exempt(&self, name: J::Value) -> JsResult<J, Value> {
        let js = self.js;
        let tool = if js.nullish(&self.tools) {
            js.undefined()
        } else {
            js.call(&self.tools, "get", &[name])?
        };
        Ok(json!(
            js.equal(&js.opt_get(&tool, "completionExempt")?, &js.boolean(true))
        ))
    }

    fn effect(&self, effect: &str, value: &Value) -> JsResult<J, Value> {
        let js = self.js;
        let progress = &self.progress;
        let result = match effect {
            "dispatched" => json!(!js.equal(&js.get(&self.event, "dispatched")?, &js.boolean(false))),
            "isSubmission" => json!(js.equal(&self.name()?, &js.string("submit_result"))),
            "completionExempt" => self.exempt(self.name()?)?,
            "hasCompletion" => json!(!js.is_undefined(&js.get(&self.state, "completion")?)),
            "submissionError" => json!(js.equal(&self.result("isError")?, &js.boolean(true))),
            "accepted" => json!(js.equal(&js.opt_get(&self.result("value")?, "accepted")?, &js.boolean(true))),
            "hasCandidate" => json!(!js.is_undefined(&js.get(progress, "completionCandidate")?)),
            "stepCalls" => self.submission_positions()?,
            "siblingExempt" => self.exempt(js.get(&js.get(progress, "stepCalls")?, &value.to_string())?)?,
            _ => {
                self.update(effect, value)?;
                Value::Null
            }
        };
        Ok(result)
    }

    fn submission_positions(&self) -> JsResult<J, Value> {
        let js = self.js;
        let calls = js.get(&self.progress, "stepCalls")?;
        let submission = js.string("submit_result");
        Ok(Value::Array(
            js.elements(&calls)?
                .iter()
                .map(|call| json!(js.equal(call, &submission).then_some("submit_result")))
                .collect(),
        ))
    }

    fn update(&self, effect: &str, value: &Value) -> JsResult<J, ()> {
        let js = self.js;
        let state = &self.state;
        let progress = &self.progress;
        match effect {
            "resetStep" => {
                js.set(progress, "stepCalls", &js.array(&[])?)?;
                js.set(progress, "completionCandidate", &js.undefined())?;
            }
            "rememberCall" => {
                js.call(&js.get(progress, "stepCalls")?, "push", &[self.name()?])?;
            }
            "resetCompletion" => {
                if value == true {
                    js.set(state, "completionInvalidated", &js.string("tool"))?;
                }
                js.set(state, "completion", &js.undefined())?;
                js.set(state, "unverifiedAnswers", &js.number(0.0))?;
            }
            "captureSubmission" => {
                let candidate = js.call(self.hooks, "completion", &[self.result("value")?])?;
                js.set(progress, "completionCandidate", &candidate)?;
            }
            "commitSubmission" => {
                js.set(state, "completion", &js.get(progress, "completionCandidate")?)?;
                let history = js.get(&js.get(progress, "options")?, "history")?;
                js.set(
                    state,
                    "completionSeq",
                    &js.get(&js.call(&history, "entries", &[])?, "length")?,
                )?;
                js.set(state, "completionInvalidated", &js.undefined())?;
            }
            _ => return Err(js.error("Error", "Unknown agent mode progress effect")),
        }
        Ok(())
    }
}
