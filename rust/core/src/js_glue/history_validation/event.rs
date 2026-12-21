use super::{content, reject, validate_targets};
use crate::js_glue::{Js, JsResult, Type, history_metadata, sync_policy};
use serde_json::{Value, json};

pub(super) const EVENT_KINDS: &[&str] = &[
    "user",
    "assistant",
    "tool-call",
    "tool-result",
    "compaction-start",
    "compaction-prune",
    "compaction-summary",
    "compaction-end",
];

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
    let view = Event {
        js,
        event,
        path,
        seq,
        state,
        native_clone,
    };
    match js.text(&kind).as_deref() {
        Some("user") => view.message().map(|_| ()),
        Some("assistant") => {
            view.message()?;
            view.metadata("assistant", (view.event.clone(), view.path.clone()), js.undefined())
        }
        Some("tool-call") => view.tool_call(),
        Some("tool-result") => view.tool_result(),
        Some("compaction-start") => view.start(),
        Some("compaction-prune") => {
            view.nonempty("callId")?;
            view.metadata("prune", (view.event.clone(), view.path.clone()), view.seq.clone())
        }
        Some("compaction-summary") => view.summary(),
        Some("compaction-end") => view.end(),
        _ => Ok(()),
    }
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

    fn message(&self) -> JsResult<J> {
        let message = self.get("message")?;
        let path = self.suffix(".message")?;
        validate_message(self.js, message.clone(), &path, (self.state, self.native_clone))?;
        Ok(message)
    }

    fn metadata(&self, phase: &str, (value, path): (J::Value, J::Value), extra: J::Value) -> JsResult<J, ()> {
        history_metadata::check(self.js, phase, (value, path), extra)
    }

    fn tool_call(&self) -> JsResult<J, ()> {
        let js = self.js;
        let id = self.nonempty("callId")?;
        let ids = js.get_static(self.state, "toolCallEventIds")?;
        let duplicate = js.call_static(&ids, "has", std::slice::from_ref(&id))?;
        self.metadata("toolCall", (self.event.clone(), self.path.clone()), duplicate)?;
        js.call_static(&ids, "add", &[id])?;
        Ok(())
    }

    fn tool_result(&self) -> JsResult<J, ()> {
        let call = self.nonempty("callId")?;
        self.message()?;
        self.metadata("toolResult", (self.get("message")?, self.suffix(".message")?), call)?;
        content::validate(
            self.js,
            "result",
            self.get("result")?,
            (&self.suffix(".result")?, self.state),
        )
    }

    fn start(&self) -> JsResult<J, ()> {
        let id = self.nonempty("compactionId")?;
        self.guard(&id, 1)?;
        self.choice("trigger", &["pressure", "context-overflow", "manual"])?;
        self.timestamp()?;
        self.record(id, 1)
    }

    fn guard(&self, id: &J::Value, action: u32) -> JsResult<J, ()> {
        let js = self.js;
        let index = js.get_static(self.state, "index")?;
        let code = js.call_static(&index, "compactionGuard", &[id.clone(), js.number(f64::from(action))])?;
        let label = match js.numeric(&code) {
            Some(1.0) => return reject(js, self.suffix(" has no matching compaction-start")?),
            Some(2.0) => "duplicate compaction id '",
            Some(3.0) => "duplicate compaction summary for '",
            Some(4.0) => return reject(js, self.suffix(" appears after compaction-end")?),
            Some(5.0) => "duplicate compaction end for '",
            _ => return Ok(()),
        };
        reject(
            js,
            js.call_static(&js.string(label), "concat", &[id.clone(), js.string("'")])?,
        )
    }

    fn record(&self, id: J::Value, action: u32) -> JsResult<J, ()> {
        let js = self.js;
        let index = js.get_static(self.state, "index")?;
        js.call_static(&index, "recordCompaction", &[id, js.number(f64::from(action))])?;
        Ok(())
    }

    fn choice(&self, key: &'static str, choices: &[&str]) -> JsResult<J, ()> {
        let js = self.js;
        let value = self.get(key)?;
        if choices.iter().any(|choice| js.equal(&value, &js.string(choice))) {
            return Ok(());
        }
        reject(js, self.suffix(&format!(".{key} is invalid"))?)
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

    fn summary(&self) -> JsResult<J, ()> {
        let js = self.js;
        let id = self.nonempty("compactionId")?;
        self.guard(&id, 2)?;
        self.nonempty("summary")?;
        let seq = js.numeric(&self.seq).unwrap_or(f64::NAN);
        let targets = self.get("shadowedSeqs")?;
        if !js.is_array(&targets)? || !validate_targets(js, &targets, seq)? {
            return reject(
                js,
                self.suffix(".shadowedSeqs must contain unique earlier sequence numbers")?,
            );
        }
        let index = js.get_static(self.state, "index")?;
        let missing = js.call_static(
            &index,
            "firstInvisible",
            &[self.get("shadowedSeqs")?, js.boolean(false)],
        )?;
        if let Some(position) = js.numeric(&missing).filter(|position| *position >= 0.0) {
            let seq = js.get(&self.get("shadowedSeqs")?, &position.to_string())?;
            let prefix = self.suffix(".shadowedSeqs references non-visible message ")?;
            return reject(js, js.call_static(&prefix, "concat", &[seq])?);
        }
        self.metadata("summary", (self.event.clone(), self.path.clone()), js.undefined())?;
        self.record(id, 2)
    }

    fn end(&self) -> JsResult<J, ()> {
        let js = self.js;
        let id = self.nonempty("compactionId")?;
        self.guard(&id, 3)?;
        self.choice("status", &["completed", "failed"])?;
        self.timestamp()?;
        self.metadata("end", (self.event.clone(), self.path.clone()), js.undefined())?;
        let flags = if js.equal(&self.get("status")?, &js.string("completed")) {
            if js.is_undefined(&self.get("error")?) { 1 } else { 3 }
        } else {
            self.nonempty("error")?;
            if !js.is_undefined(&self.get("backoffReason")?)
                || !js.is_undefined(&self.get("thresholdTokens")?)
                || !js.is_undefined(&self.get("estimatedNonCompactableTokens")?)
            {
                4
            } else {
                0
            }
        };
        let index = js.get_static(self.state, "index")?;
        let outcome = js.call_static(&index, "finishCompaction", &[id, js.number(f64::from(flags))])?;
        let suffix = match js.numeric(&outcome) {
            Some(1.0) => " completed without a compaction-summary",
            Some(2.0) => ".error is only valid for failed compaction",
            Some(3.0) => " failed compaction cannot carry completed metrics",
            _ => return Ok(()),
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
