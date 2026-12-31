use super::{Js, JsResult};
use crate::{js_glue::Type, team::member_support};

pub(super) fn text<J: Js>(js: J, response: &J::Value) -> JsResult<J> {
    let value = js.opt_get(response, "text")?;
    Ok(if js.type_of(&value) == Type::String {
        value
    } else {
        js.string("")
    })
}

fn outcome<J: Js>(js: J, value: &J::Value, property: &str) -> JsResult<J> {
    js.opt_get(&js.get(value, "outcome")?, property)
}

pub(super) fn structured<J: Js>(js: J, response: &J::Value) -> JsResult<J> {
    if js.type_of(response) != Type::Object {
        return Ok(js.undefined());
    }
    let value = outcome(js, response, "completion")?;
    if js.nullish(&value) {
        js.get(response, "completion")
    } else {
        Ok(value)
    }
}

pub(in crate::js_glue) fn failure<J: Js>(js: J, response: &J::Value) -> JsResult<J> {
    if js.type_of(response) != Type::Object {
        return Ok(js.undefined());
    }
    Ok(member_support::wake_error(Answer(js, response))?.unwrap_or_else(|| js.undefined()))
}

struct Answer<'a, J: Js>(J, &'a J::Value);

impl<J: Js> member_support::WakeAnswer for Answer<'_, J> {
    type Reason = J::Value;
    type Text = J::Value;
    type Error = J::Error;

    fn yielded(&self) -> JsResult<J, bool> {
        self.flag("yielded", true)
    }

    fn reason(&self) -> JsResult<J> {
        let reason = outcome(self.0, self.1, "reason")?;
        if self.0.nullish(&reason) {
            self.0.get(self.1, "stopReason")
        } else {
            Ok(reason)
        }
    }

    fn incomplete(&self) -> JsResult<J, bool> {
        self.flag("completed", false)
    }

    fn is(&self, reason: &Self::Reason, kind: &str) -> JsResult<J, bool> {
        Ok(self.0.equal(&self.0.opt_get(reason, "kind")?, &self.0.string(kind)))
    }

    fn failure(&self) -> JsResult<J, Option<J::Value>> {
        let metadata = self.0.opt_get(&outcome(self.0, self.1, "reason")?, "failure")?;
        let message = self.0.opt_get(&metadata, "message")?;
        Ok((self.0.type_of(&message) == Type::String).then_some(message))
    }

    fn describe(&self, reason: Self::Reason, (before, fallback, after): (&str, &str, &str)) -> JsResult<J> {
        let js = self.0;
        let kind = js.opt_get(&reason, "kind")?;
        let kind = if js.nullish(&kind) {
            js.string(fallback)
        } else {
            js.global_call("String", &[kind])?
        };
        let concat = js.get(&js.get(&js.global_value("String")?, "prototype")?, "concat")?;
        js.invoke(&concat, &js.string(before), &[kind, js.string(after)])
    }
}

impl<J: Js> Answer<'_, J> {
    fn flag(&self, name: &str, value: bool) -> JsResult<J, bool> {
        let js = self.0;
        let expected = js.boolean(value);
        Ok(js.equal(&outcome(js, self.1, name)?, &expected) || js.equal(&js.get(self.1, name)?, &expected))
    }
}

pub(super) fn answered<J: Js>(js: J, member: &J::Value) -> JsResult<J> {
    let response = js.opt_call(&js.get(member, "session")?, "lastOutcome", &[])?;
    if !js.is_undefined(&response) {
        let error = failure(js, &response)?;
        js.set(member, "error", &error)?;
        write_outcome(js, member, [&response, &error], true)?;
    }
    Ok(js.undefined())
}

pub(in crate::js_glue) fn record_wake<J: Js>(js: J, member: &J::Value, response: &J::Value) -> JsResult<J> {
    js.set(member, "error", &js.undefined())?;
    let error = failure(js, response)?;
    js.set(member, "error", &error)?;
    write_outcome(js, member, [response, &error], false)?;
    Ok(error)
}

fn write_outcome<J: Js>(
    js: J,
    member: &J::Value,
    [response, error]: [&J::Value; 2],
    answered: bool,
) -> JsResult<J, ()> {
    let completed = js.is_undefined(error);
    let outcome = if completed {
        js.record(&[
            ("kind", js.string("completed")),
            ("text", outcome_text(js, response, answered)?),
        ])?
    } else {
        js.record(&[("kind", js.string("failed")), ("message", error.clone())])?
    };
    let completion = structured(js, response)?;
    if !js.is_undefined(&completion) {
        js.set(&outcome, "structured", &completion)?;
    }
    if !completed && !js.equal(&outcome_text(js, response, answered)?, &js.string("")) {
        js.set(&outcome, "text", &outcome_text(js, response, answered)?)?;
    }
    js.set(member, "outcome", &outcome)
}

fn outcome_text<J: Js>(js: J, response: &J::Value, answered: bool) -> JsResult<J> {
    if answered {
        js.get(response, "text")
    } else {
        text(js, response)
    }
}
