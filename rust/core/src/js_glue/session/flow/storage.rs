use super::{Flow, Js, JsResult};
use crate::js_glue::history_host::linked::{Link, Successor, link};

/// The class of an error that keeps a message out of the history.
pub(in crate::js_glue) fn refused_entry<J: Js>(js: J, error: J::Error) -> J::Error {
    let read = || {
        let error = js.caught(error)?;
        let message = js.text(&js.get_static(&error, "message")?).unwrap_or_default();
        let full = message.starts_with("history") && message.ends_with(" limit");
        if full || message.starts_with("history entry ") || message.starts_with("duplicate ") {
            return js.named_error(if full { "RangeError" } else { "TypeError" }, js.string(&message));
        }
        Ok(error)
    };
    match read() {
        Ok(error) => js.throw(error),
        Err(error) => error,
    }
}

impl<J: Js> Flow<J> {
    pub(super) fn reach_history(&self, state: &J::Value) -> JsResult<J, ()> {
        let js = self.js;
        let active = js.opt_get_static(state, "active")?;
        let controller = js.opt_get_static(&active, "controller")?;
        if !js.nullish(&controller) {
            let event = js.opt_call(&controller, "current", &[])?;
            if matches!(
                js.text(&event).as_deref(),
                Some("span-end" | "step-end" | "assistant-message")
            ) {
                js.call_static(&js.get_static(state, "engine")?, "reachHistory", &[event])?;
            }
        }
        Ok(())
    }

    pub(super) fn storage(&self, key: &str, owner: J::Value, input: J::Value) -> JsResult<J> {
        let js = self.js;
        let state = self.state(&owner)?;
        if matches!(key, "inject" | "unanswered") {
            self.reach_history(&state)?;
        }
        if key == "inject" {
            return self.inject(owner, state, input);
        }
        if key == "unanswered" {
            let answer = js.opt_get_static(&state, "detachedUnanswered")?;
            return if js.nullish(&answer) && !js.nullish(&state) {
                js.call_static(&js.get_static(&state, "engine")?, "hasUnansweredInput", &[])
            } else {
                Ok(answer)
            };
        }
        if js.is_undefined(&state) {
            self.map(
                if key == "history" {
                    "historyExposed"
                } else {
                    "memoryExposed"
                },
                "add",
                &[owner],
            )?;
            return Ok(js.undefined());
        }
        let current = js.get(&state, key)?;
        if !js.nullish(&current) {
            return Ok(current);
        }
        let value = if key == "history" {
            self.history(&owner, &state, &js.undefined())?
        } else {
            self.memory(&owner, &state, &js.undefined())?
        };
        js.set(&state, key, &value)?;
        Ok(value)
    }
    fn inject(&self, owner: J::Value, mut state: J::Value, input: J::Value) -> JsResult<J> {
        let js = self.js;
        if !js.truthy(&state) {
            let entry = self.enter(
                &owner,
                js.object()?,
                super::Operation {
                    op: "inject",
                    config: &js.undefined(),
                    instructions: &js.undefined(),
                },
            )?;
            if js.is_undefined(&entry) || self.flag(&entry, "denial")? {
                return Err(js.throw(self.session_error(&owner)?));
            }
            state = js.get_static(&entry, "state")?;
        }
        let facts = js.array(&[
            js.string("inject"),
            input.clone(),
            self.map("closed", "has", std::slice::from_ref(&owner))?,
            js.get_static(&state, "sealed")?,
            self.foreign(&owner)?,
        ])?;
        super::super::options::dispatch(js, &facts)?;
        let engine = js.get_static(&state, "engine")?;
        let payload = js.record_static(&[("id", self.h("runTraceId", &[])?), ("input", input)])?;
        js.call_static(&engine, "inject", &[js.stringify(payload)?])
            .map_err(|error| refused_entry(js, error))
    }
    pub(super) fn memory(&self, owner: &J::Value, state: &J::Value, existing: &J::Value) -> JsResult<J> {
        let js = self.js;
        let data = js.array(&[owner.clone(), state.clone()])?;
        let mut args = vec![
            js.get_static(state, "engine")?,
            self.bind(&data, |f, d, _| {
                f.h("detachedMemory", &[f.js.get_static(d, "0")?, f.js.get_static(d, "1")?])
            })?,
        ];
        if !js.is_undefined(existing) {
            args.extend([existing.clone(), js.call_static(existing, "items", &[])?]);
        }
        js.set_static(state, "linkedMemory", &js.boolean(true))?;
        self.h("linkedMemory", &args)
    }
    pub(super) fn history(&self, owner: &J::Value, state: &J::Value, existing: &J::Value) -> JsResult<J> {
        let js = self.js;
        let policy = if self.is(&self.profile(owner)?, "retentionSource", "attached")? && !js.nullish(existing) {
            // int32y run-engine-session.ts:660
            js.call_labeled(
                existing,
                ("imageRetentionPolicy", "existing?.imageRetentionPolicy"),
                &[],
            )?
        } else {
            js.undefined()
        };
        let data = js.record_static(&[
            ("owner", owner.clone()),
            ("state", state.clone()),
            ("policy", policy.clone()),
        ])?;
        let current = self.bind(&data, |f, d, args| {
            f.reach_history(&f.js.get_static(d, "state")?)?;
            if f.js
                .is_undefined(&f.js.get_static(&f.js.get_static(d, "state")?, "checkpoint")?)
            {
                Ok(f.js.undefined())
            } else {
                f.history_model(d, args)
            }
        })?;
        let make = self.bind(&data, Self::history_model)?;
        let port = js.get_static(state, "engine")?;
        let rows = if js.nullish(existing) {
            js.undefined()
        } else {
            js.call_static(existing, "entries", &[])?
        };
        js.set_static(state, "linkedHistory", &js.boolean(true))?;
        link(
            js,
            &js.get_static(&self.host, "linkedHistoryHost")?,
            Link {
                port,
                owner: existing.clone(),
                rows,
                offset: 0.0,
                policy,
                successor: Some(Successor { current, make }),
            },
        )
    }
    fn history_model(&self, data: &J::Value, _: &[J::Value]) -> JsResult<J> {
        let js = self.js;
        let cache = js.get_static(data, "history")?;
        if !js.is_undefined(&cache) {
            return Ok(cache);
        }
        let state = js.get_static(data, "state")?;
        let owner = js.get_static(data, "owner")?;
        let saved = self.h("retainedCheckpoint", &[owner.clone(), state.clone()])?;
        let mut snapshot = js.opt_get_static(&saved, "history")?;
        if js.nullish(&snapshot) {
            snapshot = js.parse(js.call_static(&js.get_static(&state, "engine")?, "snapshot", &[])?)?;
        }
        let limits = js.get_static(&js.get_static(&owner, "options")?, "historyLimits")?;
        let mut policy = js.get_static(data, "policy")?;
        if js.nullish(&policy) {
            policy = js.get_static(&js.get_static(&owner, "options")?, "imageRetention")?;
        }
        let history = js.call_static(
            &js.get_static(&self.host, "History")?,
            "fromSnapshot",
            &[snapshot, limits, policy],
        )?;
        if !js.is_undefined(&js.get_static(&state, "retainedImages")?) {
            js.call_static(
                &history,
                "recordImageRetention",
                &[js.get_static(&state, "retainedImages")?],
            )?;
        }
        js.set_static(data, "history", &history)?;
        Ok(history)
    }
}
