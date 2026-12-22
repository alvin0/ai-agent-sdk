use super::{Flow, Js, JsResult};

impl<J: Js> Flow<J> {
    pub(super) fn storage(&self, key: &str, owner: J::Value, input: J::Value) -> JsResult<J> {
        let js = self.js;
        let state = self.state(&owner)?;
        if key == "inject" {
            return self.inject(owner, state, input);
        }
        if key == "unanswered" {
            let answer = js.opt_get(&state, "detachedUnanswered")?;
            return if js.nullish(&answer) && !js.nullish(&state) {
                js.call(&js.get(&state, "engine")?, "hasUnansweredInput", &[])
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
            state = js.get(&entry, "state")?;
        }
        let facts = js.array(&[
            js.string("inject"),
            input.clone(),
            self.map("closed", "has", std::slice::from_ref(&owner))?,
            js.get(&state, "sealed")?,
            self.foreign(&owner)?,
        ])?;
        super::super::options::dispatch(js, &facts)?;
        let engine = js.get(&state, "engine")?;
        let payload = js.record(&[("id", self.h("runTraceId", &[])?), ("input", input)])?;
        js.call(&engine, "inject", &[js.stringify(payload)?])
    }
    pub(super) fn memory(&self, owner: &J::Value, state: &J::Value, existing: &J::Value) -> JsResult<J> {
        let js = self.js;
        let data = js.array(&[owner.clone(), state.clone()])?;
        let mut args = vec![
            js.get(state, "engine")?,
            self.bind(&data, |f, d, _| {
                f.detached(&f.js.get_static(d, "0")?, &f.js.get_static(d, "1")?)
            })?,
        ];
        if !js.is_undefined(existing) {
            args.extend([existing.clone(), js.call(existing, "items", &[])?]);
        }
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
        let data = js.record(&[
            ("owner", owner.clone()),
            ("state", state.clone()),
            ("policy", policy.clone()),
        ])?;
        self.h(
            "linkedHistory",
            &[
                js.get(state, "engine")?,
                self.bind(&data, |f, d, args| {
                    if f.js.is_undefined(&f.js.get(&f.js.get(d, "state")?, "checkpoint")?) {
                        Ok(f.js.undefined())
                    } else {
                        f.history_model(d, args)
                    }
                })?,
                self.bind(&data, Self::history_model)?,
                existing.clone(),
                if js.nullish(existing) {
                    js.undefined()
                } else {
                    js.call(existing, "entries", &[])?
                },
                js.number(0.),
                policy,
            ],
        )
    }
    fn history_model(&self, data: &J::Value, _: &[J::Value]) -> JsResult<J> {
        let js = self.js;
        let cache = js.get(data, "history")?;
        if !js.is_undefined(&cache) {
            return Ok(cache);
        }
        let state = js.get(data, "state")?;
        let owner = js.get(data, "owner")?;
        let saved = self.retained(&owner, &state)?;
        let mut snapshot = js.opt_get(&saved, "history")?;
        if js.nullish(&snapshot) {
            snapshot = js.parse(js.call(&js.get(&state, "engine")?, "snapshot", &[])?)?;
        }
        let limits = js.get(&js.get(&owner, "options")?, "historyLimits")?;
        let mut policy = js.get(data, "policy")?;
        if js.nullish(&policy) {
            policy = js.get(&js.get(&owner, "options")?, "imageRetention")?;
        }
        let history = js.call(
            &js.get(&self.host, "History")?,
            "fromSnapshot",
            &[snapshot, limits, policy],
        )?;
        if !js.is_undefined(&js.get(&state, "retainedImages")?) {
            js.call(&history, "recordImageRetention", &[js.get(&state, "retainedImages")?])?;
        }
        js.set(data, "history", &history)?;
        Ok(history)
    }
}
