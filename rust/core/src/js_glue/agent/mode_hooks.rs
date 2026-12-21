use super::{Js, JsResult, overlay};
use crate::{
    agent_mode::{DeepModeDecision, Fact, deep_mode_decision},
    js_glue::promise::{Scope, promise},
    mode,
};
use serde_json::json;
use std::rc::Rc;

const ANSWER_LIMIT: f64 = crate::agent_mode::answer_limit::UNVERIFIED_ANSWER_LIMIT as f64;

pub(super) fn dispatch<J: Js>(js: J, operation: &str, args: &J::Value, hooks: J::Value) -> JsResult<J> {
    let first = js.get(args, "0")?;
    match operation {
        "checkPrompt" => append(js, &hooks, &first, check_prompt(js, &js.get(args, "1")?)?),
        "orphanPrompt" => append(js, &hooks, &first, "orphan"),
        _ => {
            let history = js.get(args, "1")?;
            let state = js.get(args, "2")?;
            let run = Rc::new(EndHook {
                js,
                history,
                state,
                hooks,
                user: first.clone(),
            });
            let end = js.function(move |[context, _, _]| {
                let run = Rc::clone(&run);
                promise(js, |scope| run.finish(scope, context))
            })?;
            overlay(js, first, &[("onTurnEnd", end)])
        }
    }
}

fn check_prompt<J: Js>(js: J, state: &J::Value) -> JsResult<J, &'static str> {
    let invalidated = js.get(state, "completionInvalidated")?;
    Ok(if js.is_undefined(&invalidated) {
        "check"
    } else if js.equal(&invalidated, &js.string("input")) {
        "checkInput"
    } else {
        "checkTool"
    })
}

fn append<J: Js>(js: J, hooks: &J::Value, history: &J::Value, kind: &str) -> JsResult<J> {
    let text = mode::policy("modeControlText", &json!(kind)).map_err(|error| js.error(error.name, &error.message))?;
    let source = js.record(&[
        ("kind", js.string("app")),
        ("producer", js.string("deep-mode-self-check")),
    ])?;
    let block = js.record(&[
        ("type", js.string("text")),
        ("text", js.string(text.as_str().unwrap_or_default())),
    ])?;
    let options = js.record(&[("source", source), ("content", js.array(&[block])?)])?;
    let message = js.call(hooks, "createUserMessage", &[options])?;
    js.call(
        history,
        "append",
        &[js.record(&[("kind", js.string("user")), ("message", message)])?],
    )?;
    Ok(js.undefined())
}

struct EndHook<J: Js> {
    js: J,
    history: J::Value,
    state: J::Value,
    hooks: J::Value,
    user: J::Value,
}

impl<J: Js> EndHook<J> {
    async fn finish(self: Rc<Self>, scope: Scope<J>, context: J::Value) -> JsResult<J> {
        let js = self.js;
        let entries = js.call(&self.history, "entries", &[])?;
        let draft_seq = js.get(&entries, "length")?;
        let outcome = js.call(
            &self.hooks,
            "keptOutcome",
            &[js.get(&context, "outcome")?, self.state.clone()],
        )?;
        let hook = js.opt_get(&self.user, "onTurnEnd")?;
        let decision = if js.nullish(&hook) {
            Ok(js.undefined())
        } else {
            let input = if js.equal(&outcome, &js.get(&context, "outcome")?) {
                context.clone()
            } else {
                overlay(js, context.clone(), &[("outcome", outcome)])?
            };
            js.invoke(&hook, &self.user, &[input])
        };
        let decision = scope.wait_result(decision).await?;
        match deep_mode_decision(|fact| self.fact(&context, &decision, fact), ANSWER_LIMIT)? {
            DeepModeDecision::HonorHook => return Ok(decision),
            DeepModeDecision::Ignore => return Ok(js.undefined()),
            DeepModeDecision::NudgeOrphan => {
                js.set(&self.state, "orphanMarkerNudged", &js.boolean(true))?;
                return append(js, &self.hooks, &self.history, "orphan");
            }
            DeepModeDecision::PromptWithDraft => {
                js.set(
                    &self.state,
                    "draftAnswer",
                    &js.get(&js.get(&context, "outcome")?, "text")?,
                )?;
                js.set(&self.state, "draftSeq", &draft_seq)?;
            }
            DeepModeDecision::PromptWithoutDraft => (),
        }
        append(js, &self.hooks, &self.history, check_prompt(js, &self.state)?)
    }

    fn fact(&self, context: &J::Value, decision: &J::Value, fact: Fact) -> JsResult<J, f64> {
        let js = self.js;
        let outcome = || js.get(context, "outcome");
        let observed = match fact {
            Fact::YieldOverride => js.equal(&js.opt_get(decision, "kind")?, &js.string("yield")),
            Fact::ContinueWithContext => {
                js.equal(&js.opt_get(decision, "kind")?, &js.string("continue")) && has_context(js, decision)?
            }
            Fact::Completed => js.equal(
                &js.get(&js.get(&outcome()?, "reason")?, "kind")?,
                &js.string("completed"),
            ),
            Fact::CanContinue => return Ok(as_fact(js, &js.get(context, "canContinue")?)),
            Fact::MarkerText => {
                let exact = js.get(&js.get(&self.hooks, "MarkerTest")?, "exact")?;
                let text = js.get(&outcome()?, "text")?;
                js.truthy(&js.call(&self.hooks, "matchesAnswerMarker", &[text, exact])?)
            }
            Fact::HasText => !js.equal(&js.call(&js.get(&outcome()?, "text")?, "trim", &[])?, &js.string("")),
            _ => return self.state_fact(fact),
        };
        Ok(f64::from(u8::from(observed)))
    }

    fn state_fact(&self, fact: Fact) -> JsResult<J, f64> {
        let js = self.js;
        let state = &self.state;
        let value = match fact {
            Fact::HasCompletion => js.boolean(!js.is_undefined(&js.get(state, "completion")?)),
            Fact::HasDraft => js.boolean(!js.is_undefined(&js.get(state, "draftAnswer")?)),
            Fact::AlreadyNudged => js.get(state, "orphanMarkerNudged")?,
            Fact::MarkerReply => js.get(state, "markerReply")?,
            Fact::UserAborted => js.get(state, "userAborted")?,
            Fact::IncrementAnswers => {
                let answers = js.numeric(&js.get(state, "unverifiedAnswers")?).unwrap_or_default() + 1.0;
                js.set(state, "unverifiedAnswers", &js.number(answers))?;
                return Ok(answers);
            }
            _ => return Err(js.error("RangeError", "unknown agent mode fact")),
        };
        Ok(as_fact(js, &value))
    }
}

fn as_fact<J: Js>(js: J, observed: &J::Value) -> f64 {
    js.numeric(observed)
        .unwrap_or_else(|| f64::from(u8::from(js.truthy(observed))))
}

fn has_context<J: Js>(js: J, decision: &J::Value) -> JsResult<J, bool> {
    let messages = js.get(decision, "messages")?;
    let array = js.call(&js.global_value("Array")?, "isArray", &[messages])?;
    Ok(!js.truthy(&array)
        || js
            .numeric(&js.get(&js.get(decision, "messages")?, "length")?)
            .is_some_and(|n| n > 0.0))
}
