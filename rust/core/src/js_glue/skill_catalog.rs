mod discovery;
mod lookup;

use super::{Js, JsResult, Type, callback::callback_with};
use crate::{js_json_utf16, skill};
use serde_json::{Value, json};

#[derive(Clone)]
struct Catalog<J: Js> {
    js: J,
    state: J::Value,
    hooks: J::Value,
}

pub(super) fn create<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let state = js.record(&[
        ("owner", js.get(args, "0")?),
        ("activated", js.new_instance("Map", &[])?),
        ("references", js.new_instance("Map", &[])?),
        ("tail", js.call(&js.global_value("Promise")?, "resolve", &[])?),
    ])?;
    let catalog = Catalog {
        js,
        state,
        hooks: js.get(args, "3")?,
    };
    catalog.install(js.get(args, "1")?, js.get(args, "2")?)?;
    let result = js.object()?;
    for name in [
        "discover",
        "summaries",
        "load",
        "activate",
        "isActivated",
        "activatedResources",
        "activatedSummaries",
        "activatedSkillReferences",
        "clearActivations",
        "validateReferenceOwner",
        "restoreReference",
        "readResource",
    ] {
        let hooks = catalog.hooks.clone();
        let method = callback_with(js, &catalog.state, move |js, state, args| {
            Catalog {
                js,
                state,
                hooks: hooks.clone(),
            }
            .dispatch(name, args)
        })?;
        js.set(&result, name, &method)?;
    }
    Ok(result)
}

impl<J: Js> Catalog<J> {
    fn dispatch(&self, name: &'static str, args: &[J::Value]) -> JsResult<J> {
        let js = self.js;
        let arg = |index| args.get(index).cloned().unwrap_or_else(|| js.undefined());
        match name {
            "discover" => self.discover(arg(0)),
            "summaries" => self.get("visible"),
            "load" | "activate" => self.lookup(name, (arg(0), arg(1), js.undefined())),
            "readResource" => self.lookup("read", (arg(0), arg(2), arg(1))),
            "restoreReference" => self.lookup("restore", (js.string(""), arg(1), arg(0))),
            "validateReferenceOwner" => self.reference_owner(arg(0)),
            "isActivated" => self.map("activated", "has", &[arg(0)]),
            "activatedResources" => self.map("activated", "get", &[arg(0)]),
            "activatedSummaries" => self.activated_summaries(),
            "activatedSkillReferences" => self.activated_references(),
            "clearActivations" => {
                self.map("activated", "clear", &[])?;
                self.map("references", "clear", &[])
            }
            _ => Err(js.error("TypeError", "Unknown skill catalog method")),
        }
    }

    fn get(&self, name: &str) -> JsResult<J> {
        self.js.get(&self.state, name)
    }

    fn set(&self, name: &str, value: &J::Value) -> JsResult<J, ()> {
        self.js.set(&self.state, name, value)
    }

    fn map(&self, name: &str, method: &str, args: &[J::Value]) -> JsResult<J> {
        self.js.call(&self.get(name)?, method, args)
    }

    fn hook(&self, name: &str, args: &[J::Value]) -> JsResult<J> {
        self.js.call(&self.hooks, name, args)
    }

    fn owner(&self, name: &str, args: &[J::Value]) -> JsResult<J> {
        self.js.call(&self.get("owner")?, name, args)
    }

    fn freeze(&self, value: J::Value) -> JsResult<J> {
        self.js.call(&self.js.global_value("Object")?, "freeze", &[value])
    }

    fn list(&self, value: J::Value) -> JsResult<J> {
        self.js.call(&self.js.global_value("Array")?, "from", &[value])
    }

    fn allowed(&self, id: J::Value) -> JsResult<J, bool> {
        let allowed = self.get("allowedSet")?;
        Ok(self.js.is_undefined(&allowed) || self.js.truthy(&self.js.call(&allowed, "has", &[id])?))
    }

    fn publish(&self, entries: &J::Value) -> JsResult<J, ()> {
        self.set("entries", entries)?;
        self.set("visible", &self.hook("freezeSummaries", std::slice::from_ref(entries))?)
    }

    fn publish_discovery(&self, entries: &J::Value) -> JsResult<J> {
        self.publish(entries)?;
        self.set("discovered", &self.js.boolean(true))?;
        Ok(self.js.undefined())
    }

    fn policy(
        &self,
        operation: &str,
        input: J::Value,
        mut effect: impl FnMut(&str, J::Value) -> JsResult<J>,
    ) -> JsResult<J> {
        let js = self.js;
        let mut thrown = None;
        let input = to_json(js, input)?;
        let result = skill::dispatch(operation, &input, &mut |name, payload| {
            from_json(js, payload)
                .and_then(|value| effect(name, value))
                .and_then(|value| to_json(js, value))
                .map_err(|error| {
                    thrown = Some(error);
                    json!({"handle": 0})
                })
        });
        match result {
            Ok(value) => from_json(js, value),
            Err(fault) if fault.get("handle").and_then(Value::as_u64) == Some(0) => {
                Err(thrown.unwrap_or_else(|| js.error("Error", "Skill catalog callback error was lost")))
            }
            Err(fault) => Err(js.error(
                match fault.get("name").and_then(Value::as_str) {
                    Some("TypeError") => "TypeError",
                    Some("RangeError") => "RangeError",
                    _ => "Error",
                },
                fault.get("message").and_then(Value::as_str).unwrap_or_default(),
            )),
        }
    }

    fn install(&self, sources: J::Value, options: J::Value) -> JsResult<J, ()> {
        let js = self.js;
        let entries = js.new_instance("Map", &[])?;
        let mut allowed = js.undefined();
        let limits = self.policy("catalogInstall", js.null(), |name, value| match name {
            "maxSkills" | "maxCatalogBytes" => {
                let value = js.get(&options, name)?;
                Ok(
                    if js.nullish(&value) || js.numeric(&value).is_some_and(f64::is_finite) {
                        value
                    } else {
                        js.boolean(false)
                    },
                )
            }
            "captureSources" => {
                self.set("strictCandidates", &js.get(&options, "strictCandidates")?)?;
                self.set("onDiagnostic", &js.get(&options, "onDiagnostic")?)?;
                self.set(
                    "sources",
                    &self.hook("captureCatalogSources", std::slice::from_ref(&sources))?,
                )?;
                Ok(js.undefined())
            }
            "allowlist" => {
                if !js.is_undefined(&js.get(&options, "allowedSkillIds")?) {
                    allowed = self.allowlist(js.get(&options, "allowedSkillIds")?)?;
                }
                Ok(allowed.clone())
            }
            "validateId" => self.hook("validateSkillId", &[value, js.string("allowed skill")]),
            "installAllowlist" => {
                if !js.is_undefined(&allowed) {
                    self.set("allowed", &self.freeze(allowed.clone())?)?;
                    self.set("allowedSet", &js.new_instance("Set", std::slice::from_ref(&allowed))?)?;
                }
                Ok(js.undefined())
            }
            "sourceRows" => self.source_rows(),
            "bytes" => self.hook("catalogEntryBytes", &[self.source(&value)?]),
            "install" => self.install_direct(&entries, self.source(&value)?),
            "publish" => {
                self.publish(&entries)?;
                Ok(js.undefined())
            }
            _ => Err(js.error("Error", "Unexpected catalog setup effect")),
        })?;
        self.set("maxSkills", &js.get(&limits, "0")?)?;
        self.set("maxCatalogBytes", &js.get(&limits, "1")?)
    }

    fn allowlist(&self, input: J::Value) -> JsResult<J> {
        let js = self.js;
        let iterator = super::agent::sync_iterator(js, &input)?;
        let next = js.get(&iterator, "next")?;
        let mut ids = Vec::new();
        loop {
            let row = js.invoke(&next, &iterator, &[])?;
            if js.truthy(&js.get(&row, "done")?) {
                return js.array(&ids);
            }
            ids.push(js.get(&row, "value")?);
        }
    }

    fn source_rows(&self) -> JsResult<J> {
        let js = self.js;
        let mut rows = Vec::new();
        for source in js.elements(&self.get("sources")?)? {
            rows.push(js.boolean(self.direct(&source)? && self.allowed(js.get(&source, "id")?)?));
        }
        js.array(&rows)
    }

    fn install_direct(&self, entries: &J::Value, source: J::Value) -> JsResult<J> {
        let js = self.js;
        let id = js.get(&source, "id")?;
        let entry = js.record(&[
            ("summary", self.hook("skillSummary", std::slice::from_ref(&source))?),
            ("direct", source),
        ])?;
        self.hook("addUnique", &[entries.clone(), id, entry])
    }

    fn source(&self, index: &J::Value) -> JsResult<J> {
        let js = self.js;
        let key = js.global_call("String", std::slice::from_ref(index))?;
        js.get(&self.get("sources")?, &js.text(&key).unwrap_or_default())
    }

    fn direct(&self, source: &J::Value) -> JsResult<J, bool> {
        Ok(self.js.equal(
            &self.js.get(source, "kind")?,
            &self.js.string(crate::skill::INLINE_KIND),
        ))
    }

    fn activated_summaries(&self) -> JsResult<J> {
        let js = self.js;
        let rows = js.elements(&self.get("visible")?)?.into_iter().map(|summary| {
            let found = js.truthy(&self.map("activated", "has", &[js.get(&summary, "id")?])?);
            Ok::<_, J::Error>((summary, found))
        });
        let active = crate::skill::ownership::active_summaries(rows)?;
        self.freeze(js.array(&active)?)
    }

    fn activated_references(&self) -> JsResult<J> {
        let js = self.js;
        let references = self.list(self.map("references", "values", &[])?)?;
        let compare = js.function(move |[left, right, _]| {
            js.call(&js.get(&left, "id")?, "localeCompare", &[js.get(&right, "id")?])
        })?;
        self.freeze(js.call(&references, "sort", &[compare])?)
    }

    fn provider(&self, id: &J::Value) -> JsResult<J> {
        let js = self.js;
        let sources = js.elements(&self.get("sources")?)?.into_iter().map(|source| {
            let plugin = if js.truthy(&self.hook("isRuntimeProvider", std::slice::from_ref(&source))?) {
                js.text(&js.get(&source, "id")?)
            } else {
                None
            };
            Ok::<_, J::Error>((source, plugin))
        });
        Ok(
            crate::skill::ownership::find_owner(&js.text(id).unwrap_or_default(), sources)?
                .unwrap_or_else(|| js.undefined()),
        )
    }

    fn reference_owner(&self, value: J::Value) -> JsResult<J> {
        let js = self.js;
        let mut reference = js.undefined();
        self.policy("catalogOwner", js.null(), |name, _| {
            if name == "owner" {
                reference = self.hook("captureSkillReference", std::slice::from_ref(&value))?;
                return Ok(js.boolean(!js.is_undefined(&self.provider(&js.get(&reference, "provider")?)?)));
            }
            let error = js.construct(
                &js.get(&self.hooks, "AgentSdkError")?,
                &[
                    js.string(&crate::skill::provider::SkillCatalogError::MissingProvider.to_string()),
                    js.get(&self.hooks, "referenceInvalidCode")?,
                ],
            )?;
            Err(js.throw(error))
        })?;
        Ok(reference)
    }

    fn runtime_options(&self, options: &J::Value) -> JsResult<J> {
        let js = self.js;
        let result = js.object()?;
        if !js.is_undefined(&js.get(options, "cwd")?) {
            js.set(&result, "cwd", &js.get(options, "cwd")?)?;
        }
        js.set(&result, "signal", &signal(js, options)?)?;
        js.set(
            &result,
            "logger",
            &self.hook("skillProviderLogger", &[self.get("owner")?])?,
        )?;
        self.freeze(result)
    }
}

pub(super) fn from_json<J: Js>(js: J, value: Value) -> JsResult<J> {
    js.parse(js.string(&js_json_utf16::decode_with(value.to_string(), true)))
}

pub(super) fn to_json<J: Js>(js: J, value: J::Value) -> JsResult<J, Value> {
    // Wrap the result so undefined and opaque thrown values have the same
    // treatment as the synchronous binding's existing reply envelopes.
    let json = js.stringify(js.record(&[("value", value)])?)?;
    let raw = js.text(&json).unwrap_or_default();
    let mut value: Value =
        serde_json::from_str(&js_json_utf16::encode(&raw)).map_err(|error| js.error("Error", &error.to_string()))?;
    Ok(value.get_mut("value").map_or(Value::Null, Value::take))
}

pub(super) fn signal<J: Js>(js: J, options: &J::Value) -> JsResult<J> {
    let signal = js.get(options, "signal")?;
    if js.nullish(&signal) {
        js.get(&js.new_instance("AbortController", &[])?, "signal")
    } else {
        Ok(signal)
    }
}

pub(super) fn throw_if_aborted<J: Js>(js: J, signal: &J::Value) -> JsResult<J, ()> {
    if js.equal(&js.opt_get(signal, "aborted")?, &js.boolean(true)) {
        return Err(abort_error(js, signal));
    }
    Ok(())
}

fn abort_error<J: Js>(js: J, signal: &J::Value) -> J::Error {
    match js.get(signal, "reason") {
        Ok(value) if !js.nullish(&value) => js.throw(value),
        Ok(_) => js.error("Error", "skill discovery aborted"),
        Err(error) => error,
    }
}

fn defined<J: Js>(js: J, object: &J::Value, name: &str) -> JsResult<J, bool> {
    Ok(js.type_of(&js.opt_get(object, name)?) != Type::Undefined)
}
