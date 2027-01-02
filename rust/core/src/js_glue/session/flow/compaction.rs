use super::{Flow, Js, JsResult};
use crate::js_glue::Type;
use crate::js_glue::run_effects::compact::Compaction;
use crate::run_engine::agent::Preparation;

impl<J: Js> Flow<J> {
    fn failure(&self, owner: &J::Value, entry: &J::Value) -> JsResult<J, Option<J::Value>> {
        let js = self.js;
        if js.is_undefined(entry) {
            return Ok(Some(self.session_error(owner)?));
        }
        let denial = js.get_static(entry, "denial")?;
        Ok(js.truthy(&denial).then_some(denial))
    }
    pub(super) fn later(&self, callback: J::Value) -> JsResult<J> {
        let js = self.js;
        js.call_static(
            &js.call_static(&js.global_value("Promise")?, "resolve", &[])?,
            "then",
            &[callback],
        )
    }
    pub(super) fn scope(&self, entry: &J::Value, controller: &J::Value) -> JsResult<J> {
        let js = self.js;
        let signal = js.get_static(&js.get_static(entry, "invocation")?, "signal")?;
        let scope = self.h("runAbortScope", &[controller.clone(), signal])?;
        js.set_static(entry, "scope", &scope)?;
        Ok(scope)
    }
    pub(super) fn compact(
        &self,
        owner: J::Value,
        invocation: J::Value,
        (config, public): (J::Value, bool),
    ) -> JsResult<J> {
        let js = self.js;
        let call = match (public, js.type_of(&invocation)) {
            (false, _) | (_, Type::Object | Type::Function) => invocation,
            (_, Type::Null) => {
                let message = js.string("Cannot read properties of null (reading 'signal')");
                let error = js.new_instance("TypeError", &[message])?;
                return js.call_static(&js.global_value("Promise")?, "reject", &[error]);
            }
            _ => js.object()?,
        };
        let entry = self.enter(
            &owner,
            call,
            super::Operation {
                op: "compact",
                config: &js.undefined(),
                instructions: &js.undefined(),
            },
        )?;
        let done = if let Some(error) = self.failure(&owner, &entry)? {
            js.call_static(&js.global_value("Promise")?, "reject", &[error])?
        } else {
            js.set_static(&entry, "owner", &owner)?;
            js.set_static(&entry, "configuration", &config)?;
            let state = js.get_static(&entry, "state")?;
            let controller = js.new_instance("AbortController", &[])?;
            self.scope(&entry, &controller)?;
            let tools = self.select(js.get_static(&state, "toolSlots")?, &js.get_static(&state, "tools")?)?;
            let [schemas, ..] = self.surface(&owner, &self.profile(&owner)?, &tools)?;
            js.set_static(&entry, "schemas", &schemas)?;
            let pending = self.later(self.bind(&entry, Self::compact_start)?)?;
            let done = js.call_static(
                &pending,
                "finally",
                &[self.bind(&entry, |f, d, _| {
                    f.h("expireReleaseActive", &[f.js.get_static(d, "state")?])?;
                    f.js.call_static(&f.js.get_static(d, "scope")?, "dispose", &[])
                })?],
            )?;
            js.set_static(
                &state,
                "active",
                &js.record_static(&[("controller", controller), ("done", done.clone())])?,
            )?;
            done
        };
        if !public {
            return Ok(done);
        }
        self.compact_result(done)
    }
    fn compact_result(&self, done: J::Value) -> JsResult<J> {
        let js = self.js;
        js.call_static(
            &done,
            "then",
            &[js.entry("compactResult", |js, [result, _, _]| {
                if !js.is_undefined(&js.get_static(&result, "failure")?) {
                    return Err(js.throw(js.get_static(&result, "failure")?));
                }
                js.get_static(&result, "result")
            })?],
        )
    }
    pub(super) fn discover(&self, d: &J::Value, _: &[J::Value]) -> JsResult<J> {
        let js = self.js;
        let owner = js.get_static(d, "owner")?;
        let signal = js.get_static(&js.get_static(d, "scope")?, "signal")?;
        let pending = js.get_static(&js.get_static(d, "state")?, "pendingSkills")?;
        self.discover_skills(&owner, [signal, pending])
    }
    pub(super) fn discovered(&self, state: &J::Value) -> JsResult<J> {
        let js = self.js;
        js.call_static(
            &js.global_value("Reflect")?,
            "deleteProperty",
            &[state.clone(), js.string("pendingSkills")],
        )
    }
    fn compact_start(&self, d: &J::Value, _: &[J::Value]) -> JsResult<J> {
        let js = self.js;
        let discovery = self.flag(&js.get_static(&js.get_static(d, "grant")?, "run")?, "discovery")?;
        let accounting = !js.is_undefined(&js.get_static(d, "configuration")?);
        let preparation = Preparation::manual(discovery, accounting);
        if !matches!(preparation, Preparation::Ready) {
            let ready = self.bind(d, |f, d, args| {
                f.discovered(&f.js.get_static(d, "state")?)?;
                f.compact_ready(d, args)
            })?;
            if matches!(preparation, Preparation::Discover) {
                return self.h("follow", &[self.bind(d, Self::discover)?, ready]);
            }
            // The run of a runtime reports the failure.
            let skills = self.h("adopt", &[self.bind(d, Self::discover)?])?;
            let refused = self.bind(d, |f, d, args| {
                let error = args.first().cloned().unwrap_or_else(|| f.js.undefined());
                f.js.set_static(d, "refused", &f.js.record_static(&[("error", error)])?)?;
                f.compact_ready(d, &[])
            })?;
            js.call_static(&skills, "then", &[ready, refused])
        } else {
            self.h("adopt", &[self.bind(d, Self::compact_ready)?])
        }
    }
    fn compact_ready(&self, d: &J::Value, _: &[J::Value]) -> JsResult<J> {
        let js = self.js;
        let owner = js.get_static(d, "owner")?;
        let state = js.get_static(d, "state")?;
        let engine = js.get_static(&state, "engine")?;
        let policy = self.compaction(&owner, &self.profile(&owner)?)?;
        let options = js.record_static(&[
            ("lifecycle", js.get_static(&state, "lifecycle")?),
            ("signal", js.get_static(&js.get_static(d, "scope")?, "signal")?),
        ])?;
        let config = js.get_static(d, "configuration")?;
        if !js.is_undefined(&config) {
            js.extend(&options, &[("configuration", config.clone())])?;
        }
        let refused = js.get_static(d, "refused")?;
        if !js.is_undefined(&refused) {
            js.extend(&options, &[("refused", refused)])?;
        }
        let compaction = Compaction {
            api: self.host.clone(),
            owner,
            engine,
            invocation: js.get_static(d, "invocation")?,
            policy,
            memo: self.model_memo(&state)?,
        };
        compaction.manual(js, js.get_static(d, "schemas")?, options)
    }
}
