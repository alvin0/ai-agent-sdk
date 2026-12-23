use super::{
    Js, JsResult,
    callback::call_value,
    promise::{Scope, promise, race_abort},
    skill_catalog::{signal, throw_if_aborted},
    skill_catalog_entries::{add, is_runtime, summary},
    skill_provider_snapshot::bytes,
};
use crate::skills::{CatalogDecision, SkillCatalogAdmission};
use std::{cell::RefCell, rc::Rc};

pub(super) fn collect<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let sources = js.get_static(args, "0")?;
    let config = js.get_static(args, "1")?;
    let abort = js.get_static(args, "2")?;
    let commit = js.get_static(args, "3")?;
    let empty = js.get_static(args, "4")?;
    let hooks = js.get_static(args, "5")?;
    let pending = Rc::new(RefCell::new(None));
    let callbacks = js.record(&[("catalog.empty", empty.clone()), ("catalog.commit", commit)])?;
    for (effect, kind) in [
        ("catalog.source", "source"),
        ("catalog.direct", "direct"),
        ("catalog.runtime", "runtime"),
        ("catalog.legacy", "legacy"),
    ] {
        let sources = sources.clone();
        let config = config.clone();
        let pending = pending.clone();
        let abort = abort.clone();
        let hooks = hooks.clone();
        let callback = js.function(move |[slot, _, _]| {
            let key = js.global_call("String", &[slot])?;
            let source = js.get(&sources, &js.text(&key).unwrap_or_default())?;
            if kind == "source" {
                return source_kind(js, &hooks, &source);
            }
            let previous = pending.borrow().clone();
            let collector = if let Some(previous) = previous {
                previous
            } else {
                let next = Rc::new(Collector::new(
                    js,
                    hooks.clone(),
                    js.invoke(&config, &js.undefined(), &[])?,
                )?);
                pending.replace(Some(next.clone()));
                next
            };
            if kind == "direct" {
                collector.direct(source)?;
                return Ok(js.undefined());
            }
            let abort = abort.clone();
            promise(js, |scope| async move {
                collector.provider(&scope, source, (abort, kind == "runtime")).await?;
                Ok(js.undefined())
            })
        })?;
        js.define(&callbacks, effect, &callback)?;
    }
    let input = js.record(&[
        ("count", js.get_static(&sources, "length")?),
        ("empty", js.boolean(!js.is_undefined(&empty))),
    ])?;
    let actual = signal(js, &js.record(&[("signal", abort)])?)?;
    js.call_static(
        &hooks,
        "agentTask",
        &[js.string("skillDiscovery"), input, callbacks, actual],
    )
}

fn source_kind<J: Js>(js: J, hooks: &J::Value, source: &J::Value) -> JsResult<J> {
    if js.equal(&js.get_static(source, "kind")?, &js.string("skill")) {
        return Ok(js.string("skill"));
    }
    Ok(js.string(if is_runtime(js, hooks, source)? {
        "runtime"
    } else {
        "legacy"
    }))
}

struct Collector<J: Js> {
    js: J,
    hooks: J::Value,
    config: J::Value,
    ids: J::Value,
    admission: RefCell<SkillCatalogAdmission>,
}

impl<J: Js> Collector<J> {
    fn new(js: J, hooks: J::Value, config: J::Value) -> JsResult<J, Self> {
        let count = js.numeric(&js.get_static(&config, "maxSkills")?).unwrap_or_default();
        let bytes = js
            .numeric(&js.get_static(&config, "maxCatalogBytes")?)
            .unwrap_or_default();
        let strict = js.truthy(&js.get_static(&config, "strictCandidates")?);
        Ok(Self {
            js,
            hooks,
            config,
            ids: js.new_instance("Map", &[])?,
            admission: RefCell::new(SkillCatalogAdmission::new(count, bytes, strict)),
        })
    }

    fn direct(&self, source: J::Value) -> JsResult<J, ()> {
        let js = self.js;
        if self.allowed(js.get_static(&source, "id")?)? {
            let id = js.get_static(&source, "id")?;
            let summary = js.call_static(&self.hooks, "skillSummary", std::slice::from_ref(&source))?;
            let entry = js.record(&[("summary", summary), ("direct", source.clone())])?;
            self.add(id, (source, entry), None)?;
        }
        Ok(())
    }

    async fn provider(
        &self,
        scope: &Scope<J>,
        source: J::Value,
        (abort, runtime): (J::Value, bool),
    ) -> JsResult<J, ()> {
        let js = self.js;
        throw_if_aborted(js, &abort)?;
        let options = js.get_static(&self.config, if runtime { "runtimeOptions" } else { "legacyOptions" })?;
        let raw = call_value(js, scope, "skill.list", || {
            let result = js.call_static(&source, "list", &[options])?;
            let pending = js.call_static(&js.global_value("Promise")?, "resolve", &[result])?;
            race_abort(js, &pending, abort.clone(), "skill discovery aborted")
        })
        .await?;
        throw_if_aborted(js, &abort)?;
        if runtime {
            self.runtime(&source, raw)
        } else {
            self.legacy(&source, raw)
        }
    }

    fn runtime(&self, source: &J::Value, raw: J::Value) -> JsResult<J, ()> {
        let js = self.js;
        let options = js.record(&[
            ("maxSkills", js.get_static(&self.config, "maxSkills")?),
            ("maxBytes", js.get_static(&self.config, "maxCatalogBytes")?),
            ("onDiagnostic", js.get_static(&self.config, "onDiagnostic")?),
            ("strictCandidates", js.boolean(self.strict())),
        ])?;
        let snapshot = js.call_static(
            &self.hooks,
            "captureSkillCatalogSnapshot",
            &[source.clone(), raw, options],
        )?;
        let candidates = js.get_static(&snapshot, "candidates")?;
        let references = js.get_static(&snapshot, "references")?;
        for (candidate, reference) in js.elements(&candidates)?.into_iter().zip(js.elements(&references)?) {
            let id = js.get_static(&candidate, "id")?;
            if !self.allowed(id.clone())? {
                continue;
            }
            let entry = js.record(&[
                ("summary", summary(js, &candidate, true)?),
                ("runtimeProvider", source.clone()),
                ("reference", reference),
            ])?;
            self.add(
                id,
                (candidate.clone(), entry),
                Some((js.get_static(source, "id")?, candidate)),
            )?;
        }
        Ok(())
    }

    fn legacy(&self, source: &J::Value, raw: J::Value) -> JsResult<J, ()> {
        let js = self.js;
        if !js.is_array(&raw)? {
            return self.provider_error(source, ("TypeError", "' returned an invalid candidate list"), None);
        }
        let length = js.numeric(&js.get_static(&raw, "length")?).unwrap_or_default();
        let max = js.get_static(&self.config, "maxSkills")?;
        if self.strict() && length > js.numeric(&max).unwrap_or_default() {
            return self.provider_error(source, ("RangeError", "' exceeds the "), Some(max));
        }
        let limit = js
            .numeric(&js.get_static(&self.hooks, "maxCandidates")?)
            .unwrap_or_default();
        let mut index = 0_u32;
        while f64::from(index) < length.min(limit) {
            let raw = js.get(&raw, &index.to_string())?;
            index += 1;
            let id = js.get_static(source, "id")?;
            match js.call_static(&self.hooks, "validateCandidate", &[raw.clone(), id.clone()]) {
                Ok(_) => {}
                Err(error) if self.strict() => return Err(error),
                Err(error) => {
                    self.diagnostic((id, raw), self.candidate_error(error)?)?;
                    continue;
                }
            }
            let candidate = js.get_static(&raw, "id")?;
            if !self.allowed(candidate.clone())? {
                continue;
            }
            let entry = js.record(&[
                ("summary", summary(js, &raw, false)?),
                ("provider", source.clone()),
                ("candidate", raw.clone()),
            ])?;
            self.add(
                candidate,
                (raw.clone(), entry),
                Some((js.get_static(source, "id")?, raw)),
            )?;
        }
        if length > limit {
            let extra = js.get(&raw, &limit.to_string())?;
            self.reject((js.get_static(source, "id")?, extra), "candidate-limit", || Ok(()))?;
        }
        Ok(())
    }

    fn candidate_error(&self, error: J::Error) -> JsResult<J> {
        let js = self.js;
        let error = js.caught(error)?;
        let class = js.get_static(&self.hooks, "SkillCandidateValidationError")?;
        if js.is_instance(&error, &class)? {
            return js.get_static(&error, "reason");
        }
        Ok(js.string("candidate-invalid"))
    }

    fn provider_error(
        &self,
        source: &J::Value,
        (class, suffix): (&'static str, &str),
        limit: Option<J::Value>,
    ) -> JsResult<J, ()> {
        let js = self.js;
        let mut parts = vec![js.get_static(source, "id")?, js.string(suffix)];
        if let Some(limit) = limit {
            parts.extend([limit, js.string("-candidate limit")]);
        }
        let message = js.call_static(&js.string("skill provider '"), "concat", &parts)?;
        Err(js.throw(js.new_instance(class, &[message])?))
    }

    fn allowed(&self, id: J::Value) -> JsResult<J, bool> {
        let js = self.js;
        Ok(js.truthy(&js.call_static(&self.config, "isAllowed", &[id])?))
    }

    fn strict(&self) -> bool {
        self.admission.borrow().strict()
    }

    fn diagnostic(&self, (id, raw): (J::Value, J::Value), reason: J::Value) -> JsResult<J, ()> {
        let js = self.js;
        js.call_static(
            &self.hooks,
            "emitSkillCandidateDiagnostic",
            &[js.get_static(&self.config, "onDiagnostic")?, id, raw, reason],
        )?;
        Ok(())
    }

    fn reject(
        &self,
        (id, raw): (J::Value, J::Value),
        reason: &str,
        strict: impl FnOnce() -> JsResult<J, ()>,
    ) -> JsResult<J, ()> {
        let js = self.js;
        self.diagnostic((id.clone(), raw), js.string(reason))?;
        if self.strict() {
            strict()?;
            let message = js.call_static(
                &js.string("skill provider '"),
                "concat",
                &[id, js.string("' candidate was rejected: "), js.string(reason)],
            )?;
            return Err(js.throw(js.new_instance("TypeError", &[message])?));
        }
        Ok(())
    }

    fn add(
        &self,
        id: J::Value,
        (value, entry): (J::Value, J::Value),
        candidate: Option<(J::Value, J::Value)>,
    ) -> JsResult<J, ()> {
        let js = self.js;
        let allowed = self.allowed(id.clone())?;
        let previous = js.call_static(&self.ids, "get", std::slice::from_ref(&id))?;
        let token = if js.is_undefined(&previous) {
            js.get_static(&self.ids, "size")?
        } else {
            previous
        };
        let word = super::sync_policy::encode(js, token.clone())?
            .as_u64()
            .and_then(|word| u32::try_from(word).ok())
            .ok_or_else(|| js.error("RangeError", "Too many skill candidates"))?;
        let preflight = self.admission.borrow().preflight(word, allowed, candidate.is_some());
        if preflight == CatalogDecision::Skip {
            return Ok(());
        }
        if preflight != CatalogDecision::Accept {
            return self.decline(preflight, (id, entry), candidate);
        }
        let size = match bytes(js, value) {
            Ok(size) => size,
            Err(error) => {
                let Some((provider, raw)) = candidate else {
                    return Err(error);
                };
                return self.reject((provider, raw), "catalog-byte-limit", || Err(error));
            }
        };
        let status = self.admission.borrow_mut().commit(word, size, candidate.is_some());
        if status != CatalogDecision::Accept {
            return self.decline(status, (id, entry), candidate);
        }
        js.call_static(&self.ids, "set", &[id.clone(), token])?;
        js.call_static(&js.get_static(&self.config, "entries")?, "set", &[id, entry])?;
        Ok(())
    }

    fn decline(
        &self,
        status: CatalogDecision,
        (id, entry): (J::Value, J::Value),
        candidate: Option<(J::Value, J::Value)>,
    ) -> JsResult<J, ()> {
        let js = self.js;
        let failure = || {
            if status == CatalogDecision::Duplicate {
                add(js, &self.hooks, &js.get_static(&self.config, "entries")?, (id, entry))?;
                return Ok(());
            }
            let (limit, suffix) = if status == CatalogDecision::CountLimit {
                ("maxSkills", " entries")
            } else {
                ("maxCatalogBytes", " serialized bytes")
            };
            let message = js.call_static(
                &js.string("skill catalog exceeds "),
                "concat",
                &[js.get_static(&self.config, limit)?, js.string(suffix)],
            )?;
            Err(js.throw(js.new_instance("RangeError", &[message])?))
        };
        match candidate {
            None => failure(),
            Some((provider, raw)) => {
                let reason = match status {
                    CatalogDecision::Duplicate => "duplicate-id",
                    CatalogDecision::CountLimit => "candidate-limit",
                    _ => "catalog-byte-limit",
                };
                self.reject((provider, raw), reason, failure)
            }
        }
    }
}
