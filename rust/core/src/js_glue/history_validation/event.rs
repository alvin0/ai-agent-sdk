use super::{content, reject, validate_targets};
use crate::history::admission::ordered::{Entry, Kind, Record, Terminal};
use crate::history::admission::{self, Violation};
use crate::js_glue::{Js, JsResult, Type, history_metadata, sync_policy};
use serde_json::{Value, json};

pub(super) fn validate<J: Js>(
    js: J,
    event: J::Value,
    seq: J::Value,
    (state, native_clone): (&J::Value, bool),
) -> JsResult<J, ()> {
    let kind = js.get_static(&event, "kind")?;
    let path = js.call_static(
        &js.string("history entry "),
        "concat",
        &[seq.clone(), js.string(" "), kind.clone()],
    )?;
    let mut view = Event {
        js,
        event,
        path,
        seq,
        state,
        native_clone,
    };
    let Some(kind) = js.text(&kind).and_then(|name| Kind::parse(&name)) else {
        return Ok(());
    };
    kind.admit(&mut view)
}

struct Event<'a, J: Js> {
    js: J,
    event: J::Value,
    path: J::Value,
    seq: J::Value,
    state: &'a J::Value,
    native_clone: bool,
}

impl<J: Js> Event<'_, J> {
    fn get(&self, key: &'static str) -> JsResult<J> {
        self.js.get_static(&self.event, key)
    }

    fn suffix(&self, suffix: &str) -> JsResult<J> {
        self.js.call_static(&self.path, "concat", &[self.js.string(suffix)])
    }

    fn nonempty(&self, key: &'static str) -> JsResult<J> {
        let js = self.js;
        let value = self.get(key)?;
        if js.type_of(&value) != Type::String || js.equal(&js.call_static(&value, "trim", &[])?, &js.string("")) {
            return reject(js, self.suffix(&format!(".{key} must be a non-empty string"))?);
        }
        Ok(value)
    }

    fn validate_content(&self) -> JsResult<J> {
        let message = self.get("message")?;
        let path = self.suffix(".message")?;
        validate_message(self.js, message.clone(), &path, (self.state, self.native_clone))?;
        Ok(message)
    }

    fn metadata(&self, phase: &str, (value, path): (J::Value, J::Value), extra: J::Value) -> JsResult<J, ()> {
        history_metadata::check(self.js, phase, (value, path), extra)
    }

    fn tool_call(&self, id: J::Value) -> JsResult<J, ()> {
        let js = self.js;

        let ids = js.get_static(self.state, "toolCallEventIds")?;
        let duplicate = js.call_static(&ids, "has", std::slice::from_ref(&id))?;
        self.metadata("toolCall", (self.event.clone(), self.path.clone()), duplicate)?;
        js.call_static(&ids, "add", &[id])?;
        Ok(())
    }

    fn tool_result(&self, call: J::Value) -> JsResult<J, ()> {
        self.metadata("toolResult", (self.get("message")?, self.suffix(".message")?), call)?;
        content::validate(
            self.js,
            "result",
            self.get("result")?,
            (&self.suffix(".result")?, self.state),
        )
    }
}

impl<J: Js> Entry for Event<'_, J> {
    type Error = J::Error;
    type Id = J::Value;
    fn message(&mut self) -> JsResult<J, ()> {
        self.validate_content().map(drop)
    }
    fn call_id(&self) -> JsResult<J> {
        self.nonempty("callId")
    }
    fn check(&mut self, record: Record<Self::Id>) -> JsResult<J, ()> {
        let data = || (self.event.clone(), self.path.clone());
        match record {
            Record::Assistant => self.metadata("assistant", data(), self.js.undefined()),
            Record::Call(id) => self.tool_call(id),
            Record::Result(id) => self.tool_result(id),
            Record::Prune => self.metadata("prune", data(), self.seq.clone()),
            Record::Summary => self.summary(),
            Record::End => self.metadata("end", data(), self.js.undefined()),
        }
    }
    fn guard(&self, action: u32) -> JsResult<J> {
        let id = self.nonempty("compactionId")?;
        let js = self.js;
        let index = js.get_static(self.state, "index")?;
        let code = js.call_static(&index, "compactionGuard", &[id.clone(), js.number(f64::from(action))])?;
        let label = match admission::guard(ordinal(js.numeric(&code))) {
            Some(Violation::Field(suffix)) => return reject(js, self.suffix(suffix)?),
            Some(Violation::Duplicate(label)) => label,
            None => return Ok(id),
        };
        reject(
            js,
            js.call_static(&js.string(label), "concat", &[id.clone(), js.string("'")])?,
        )
    }

    fn record(&mut self, id: J::Value, action: u32) -> JsResult<J, ()> {
        let js = self.js;
        let index = js.get_static(self.state, "index")?;
        js.call_static(&index, "recordCompaction", &[id, js.number(f64::from(action))])?;
        Ok(())
    }

    fn timestamp(&self) -> JsResult<J, ()> {
        let js = self.js;
        let value = self.get("at")?;
        let path = self.suffix(".at")?;
        let text = if js.type_of(&value) == Type::String {
            sync_policy::encode(js, value)?
        } else {
            Value::Null
        };
        let input = json!({"value": text, "path": sync_policy::encode(js, path.clone())?});
        sync_policy::agent(js, "historyTimestamp", &input, |_, text| {
            let date = js.new_instance("Date", &[sync_policy::decode(js, text)?])?;
            let millis = js.call_static(&date, "valueOf", &[])?;
            if js.numeric(&millis).is_some_and(f64::is_nan) {
                return Ok(Value::Null);
            }
            sync_policy::encode(js, js.call_static(&date, "toISOString", &[])?)
        })?;
        Ok(())
    }

    fn terminal(&self) -> JsResult<J, Terminal> {
        self.outcome()
    }
    fn finish(&mut self, id: J::Value, flags: u32) -> JsResult<J, ()> {
        self.close(id, flags)
    }
    fn trigger(&self, choices: &[&str]) -> JsResult<J, ()> {
        self.choice("trigger", choices)
    }
    fn status(&self, choices: &[&str]) -> JsResult<J, ()> {
        self.choice("status", choices)
    }
}

impl<J: Js> Event<'_, J> {
    fn choice(&self, key: &'static str, choices: &[&str]) -> JsResult<J, ()> {
        let js = self.js;
        let value = self.get(key)?;
        if choices.iter().any(|choice| js.equal(&value, &js.string(choice))) {
            return Ok(());
        }
        reject(js, self.suffix(&format!(".{key} is invalid"))?)
    }

    fn summary(&self) -> JsResult<J, ()> {
        let js = self.js;

        self.nonempty("summary")?;
        let seq = js.numeric(&self.seq).unwrap_or(f64::NAN);
        let targets = self.get("shadowedSeqs")?;
        if !js.is_array(&targets)? || !validate_targets(js, &targets, seq)? {
            return reject(js, self.suffix(admission::SHADOWED)?);
        }
        let index = js.get_static(self.state, "index")?;
        let missing = js.call_static(
            &index,
            "firstInvisible",
            &[self.get("shadowedSeqs")?, js.boolean(false)],
        )?;
        if let Some(position) = js.numeric(&missing).filter(|position| *position >= 0.0) {
            let seq = js.get(&self.get("shadowedSeqs")?, &position.to_string())?;
            let prefix = self.suffix(admission::INVISIBLE)?;
            return reject(js, js.call_static(&prefix, "concat", &[seq])?);
        }
        self.metadata("summary", (self.event.clone(), self.path.clone()), js.undefined())
    }
}

impl<J: Js> Event<'_, J> {
    fn outcome(&self) -> JsResult<J, Terminal> {
        let js = self.js;
        Ok(if js.equal(&self.get("status")?, &js.string("completed")) {
            Terminal::Completed {
                error: !js.is_undefined(&self.get("error")?),
            }
        } else {
            self.nonempty("error")?;
            Terminal::Failed {
                completed_metrics: !js.is_undefined(&self.get("backoffReason")?)
                    || !js.is_undefined(&self.get("thresholdTokens")?)
                    || !js.is_undefined(&self.get("estimatedNonCompactableTokens")?),
            }
        })
    }

    fn close(&self, id: J::Value, flags: u32) -> JsResult<J, ()> {
        let js = self.js;
        let index = js.get_static(self.state, "index")?;
        let outcome = js.call_static(&index, "finishCompaction", &[id, js.number(f64::from(flags))])?;
        let Some(suffix) = admission::outcome(ordinal(js.numeric(&outcome))) else {
            return Ok(());
        };
        reject(js, self.suffix(suffix)?)
    }
}

pub(super) fn validate_message<J: Js>(
    js: J,
    message: J::Value,
    path: &J::Value,
    (state, native_clone): (&J::Value, bool),
) -> JsResult<J, ()> {
    if native_clone {
        let inline = match content::simple(js, &message, false)? {
            Some(fields) => Some(fields),
            None => content::simple(js, &message, true)?,
        };
        if let Some([id, role]) = inline {
            let input = json!({"kind": "message", "path": sync_policy::encode(js, path.clone())?, "value": {
                "id": sync_policy::encode(js, id)?, "role": sync_policy::encode(js, role)?,
                "content": [{"type": "text", "text": ""}], "source": {"kind": "user"},
            }});
            sync_policy::agent(js, "historyContent", &input, |kind, payload| {
                content::claim(js, state, kind, sync_policy::decode(js, payload)?)?;
                Ok(Value::Null)
            })?;
            return Ok(());
        }
    }
    content::validate(js, "message", message, (path, state))
}

fn ordinal(value: Option<f64>) -> u32 {
    (1..=5u32).find(|n| Some(f64::from(*n)) == value).unwrap_or_default()
}
