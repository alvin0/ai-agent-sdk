use super::{Catalog, throw_if_aborted};
use crate::js_glue::{
    Js, JsResult,
    agent::overlay,
    callback::bind_callback,
    promise::{promise, race_abort},
};

impl<J: Js> Catalog<J> {
    pub(super) fn discover(&self, options: J::Value) -> JsResult<J> {
        let catalog = self.clone();
        promise(self.js, |scope| async move {
            let run = catalog.enqueue_discovery(options)?;
            scope.wait_result(Ok(run)).await
        })
    }

    fn enqueue_discovery(&self, options: J::Value) -> JsResult<J> {
        let js = self.js;
        let previous = self.get("tail")?;
        let waiting = race_abort(js, &previous, js.get(&options, "signal")?, "skill discovery aborted")?;
        let data = js.record(&[("catalog", self.state.clone()), ("options", options)])?;
        let hooks = self.hooks.clone();
        let start = bind_callback(js, &data, move |[data, _, _]| {
            let catalog = Catalog {
                js,
                state: js.get(&data, "catalog")?,
                hooks: hooks.clone(),
            };
            catalog.perform_discovery(js.get(&data, "options")?)
        })?;
        let run = js.call(&waiting, "then", &[start])?;
        let tail = js.call(
            &js.global_value("Promise")?,
            "allSettled",
            &[js.array(&[previous, run.clone()])?],
        )?;
        let clear = js.function(move |_| Ok(js.undefined()))?;
        self.set("tail", &js.call(&tail, "then", &[clear])?)?;
        Ok(run)
    }

    fn perform_discovery(&self, options: J::Value) -> JsResult<J> {
        let js = self.js;
        throw_if_aborted(js, &js.get(&options, "signal")?)?;
        let next = js.new_instance("Map", &[])?;
        let catalog = self.clone();
        let entries = next.clone();
        let discovery_options = options.clone();
        let config = js.function(move |_| catalog.discovery_config(&entries, &discovery_options))?;
        let catalog = self.clone();
        let entries = next.clone();
        let commit = js.function(move |_| catalog.commit_discovery(&entries))?;
        let allowed = self.get("allowed")?;
        let limit = crate::js_glue::sync_policy::encode(js, js.opt_get(&allowed, "length")?)?
            .as_u64()
            .and_then(|n| usize::try_from(n).ok());
        let empty = if crate::skill::discovery::disabled(limit) {
            let catalog = self.clone();
            js.function(move |_| {
                catalog.map("activated", "clear", &[])?;
                catalog.set("entries", &next)?;
                catalog.set("visible", &catalog.freeze(js.array(&[])?)?)?;
                catalog.set("discovered", &js.boolean(true))?;
                Ok(js.undefined())
            })?
        } else {
            js.undefined()
        };
        let collected = self.hook(
            "collectCatalogEntries",
            &[self.get("sources")?, config, js.get(&options, "signal")?, commit, empty],
        )?;
        let visible = bind_callback(js, &self.state, move |[state, _, _]| js.get(&state, "visible"))?;
        js.call(&collected, "then", &[visible])
    }

    fn discovery_config(&self, entries: &J::Value, options: &J::Value) -> JsResult<J> {
        let js = self.js;
        let catalog = self.clone();
        let allowed = self.get("allowed")?;
        let allowed_field = [("allowedSkillIds", allowed.clone())];
        let mut legacy = options.clone();
        if !js.is_undefined(&allowed) {
            legacy = overlay(js, legacy, &allowed_field)?;
        }
        let mut runtime = self.runtime_options(options)?;
        runtime = if js.is_undefined(&allowed) {
            self.freeze(overlay(js, runtime, &[])?)?
        } else {
            self.freeze(overlay(js, runtime, &allowed_field)?)?
        };
        let strict = self.get("strictCandidates")?;
        js.record(&[
            ("entries", entries.clone()),
            ("maxSkills", self.get("maxSkills")?),
            ("maxCatalogBytes", self.get("maxCatalogBytes")?),
            (
                "strictCandidates",
                if js.nullish(&strict) { js.boolean(false) } else { strict },
            ),
            ("onDiagnostic", self.get("onDiagnostic")?),
            (
                "isAllowed",
                js.function(move |[id, _, _]| Ok(js.boolean(catalog.allowed(id)?)))?,
            ),
            ("legacyOptions", legacy),
            ("runtimeOptions", runtime),
        ])
    }

    fn commit_discovery(&self, next: &J::Value) -> JsResult<J> {
        let js = self.js;
        self.policy("catalogCommit", self.get("allowed")?, |name, id| match name {
            "exists" => js.call(next, "has", &[id]),
            "active" => self.list(self.map("activated", "keys", &[])?),
            "matches" => {
                let previous = self.map("entries", "get", std::slice::from_ref(&id))?;
                let current = js.call(next, "get", &[id])?;
                self.same_entry(previous, current)
            }
            "retire" => {
                self.map("activated", "delete", std::slice::from_ref(&id))?;
                self.map("references", "delete", &[id])?;
                Ok(js.undefined())
            }
            "publish" => self.publish_discovery(next),
            _ => Err(js.error("Error", "Unexpected catalog commit effect")),
        })
    }

    pub(super) fn same_entry(&self, previous: J::Value, current: J::Value) -> JsResult<J> {
        if self.js.is_undefined(&previous) || self.js.is_undefined(&current) {
            return Ok(self.js.boolean(false));
        }
        self.hook("sameCatalogEntry", &[previous, current])
    }
}
