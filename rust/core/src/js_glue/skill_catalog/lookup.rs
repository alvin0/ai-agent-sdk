use super::{Catalog, defined, signal, throw_if_aborted};
use crate::js_glue::{
    Js, JsResult,
    agent::overlay,
    promise::{Scope, promise},
};

const EFFECTS: &[&str] = &[
    "assertSignal",
    "discovered",
    "needsDiscovery",
    "discover",
    "entry",
    "direct",
    "loadRuntime",
    "resolveRuntime",
    "loadLegacy",
    "select",
    "loadSkill",
    "sameRevision",
    "activate",
    "validatePath",
    "isActivated",
    "resourceEntry",
    "loadedId",
    "advertised",
    "embedded",
    "readRuntime",
    "readLegacy",
    "referenceOwner",
    "invalidReference",
    "unavailableReference",
    "loadReference",
    "resolveReference",
    "sameResource",
    "publishReference",
];

#[derive(Clone)]
struct Lookup<J: Js> {
    catalog: Catalog<J>,
    state: J::Value,
}

impl<J: Js> Catalog<J> {
    pub(super) fn lookup(
        &self,
        operation: &'static str,
        (id, options, extra): (J::Value, J::Value, J::Value),
    ) -> JsResult<J> {
        let js = self.js;
        let catalog = self.clone();
        promise(js, |scope| async move {
            let state = js.record(&[("id", id.clone()), ("options", options.clone()), ("extra", extra)])?;
            let lookup = Lookup { catalog, state };
            let effects = js.object()?;
            for name in EFFECTS {
                let lookup = lookup.clone();
                let effect = js.function(move |_| lookup.effect(name))?;
                js.set(&effects, name, &effect)?;
            }
            let input = js.record(&[("operation", js.string(operation)), ("id", id)])?;
            scope
                .wait_result(lookup.catalog.hook(
                    "agentTask",
                    &[js.string("skillCatalogLookup"), input, effects, signal(js, &options)?],
                ))
                .await?;
            lookup.get(if operation == "read" { "content" } else { "skill" })
        })
    }
}

impl<J: Js> Lookup<J> {
    fn get(&self, name: &str) -> JsResult<J> {
        self.catalog.js.get(&self.state, name)
    }

    fn set(&self, name: &str, value: J::Value) -> JsResult<J> {
        self.catalog.js.set(&self.state, name, &value)?;
        Ok(self.catalog.js.undefined())
    }

    fn entry(&self) -> JsResult<J> {
        self.catalog.map("entries", "get", &[self.get("id")?])
    }

    fn is_runtime(&self, entry: &J::Value) -> JsResult<J, bool> {
        let js = self.catalog.js;
        Ok(defined(js, entry, "runtimeProvider")? && defined(js, entry, "reference")?)
    }

    fn effect(&self, name: &'static str) -> JsResult<J> {
        let catalog = &self.catalog;
        let js = catalog.js;
        match name {
            "assertSignal" => {
                throw_if_aborted(js, &js.get(&self.get("options")?, "signal")?)?;
                Ok(js.undefined())
            }
            "discovered" => catalog.get("discovered"),
            "needsDiscovery" => self.needs_discovery(),
            "discover" => self.asynchronous(name),
            "entry" => {
                let entry = self.entry()?;
                self.set("entry", entry.clone())?;
                Ok(js.string(if defined(js, &entry, "direct")? {
                    "direct"
                } else if self.is_runtime(&entry)? {
                    "runtime"
                } else {
                    "legacy"
                }))
            }
            "direct" => self.set("skill", js.opt_get(&self.get("entry")?, "direct")?),
            "resolveRuntime" => self.set("skill", self.resolve_runtime(self.get("entry")?)?),
            "loadRuntime" | "loadLegacy" | "loadSkill" | "readRuntime" | "readLegacy" | "loadReference" => {
                self.asynchronous(name)
            }
            "select" => self.set("selected", self.entry()?),
            "sameRevision" => {
                let current = self.entry()?;
                self.set("current", current.clone())?;
                catalog.same_entry(self.get("selected")?, current)
            }
            "activate" => self.activate(),
            "validatePath" => catalog.hook("validateSkillResourcePath", &[self.get("extra")?, self.get("id")?]),
            "isActivated" => catalog.owner("isActivated", &[self.get("id")?]),
            "resourceEntry" => self.resource_entry(),
            "loadedId" => js.opt_get(&self.get("skill")?, "id"),
            "advertised" => self.advertised(),
            "embedded" => self.embedded(),
            "referenceOwner" => {
                let reference = catalog.owner("validateReferenceOwner", &[self.get("extra")?])?;
                let provider = catalog.provider(&js.get(&reference, "provider")?)?;
                self.set("reference", reference)?;
                self.set("provider", provider.clone())?;
                Ok(js.boolean(!js.is_undefined(&provider)))
            }
            "invalidReference" => self.reference_error("referenceInvalid"),
            "unavailableReference" => self.reference_error("referenceUnavailable"),
            "resolveReference" => self.resolve_reference(),
            "sameResource" => catalog.hook("sameSkillResource", &[self.get("reference")?, self.get("skill")?]),
            "publishReference" => self.publish_reference(),
            _ => Err(js.error("Error", "Unexpected skill catalog lookup effect")),
        }
    }

    fn asynchronous(&self, name: &'static str) -> JsResult<J> {
        let lookup = self.clone();
        promise(
            self.catalog.js,
            |scope| async move { lookup.invoke(&scope, name).await },
        )
    }

    async fn invoke(&self, scope: &Scope<J>, name: &str) -> JsResult<J> {
        let catalog = &self.catalog;
        let js = catalog.js;
        let options = self.get("options")?;
        let entry = self.get("entry")?;
        match name {
            "discover" => {
                scope.wait_result(catalog.owner("discover", &[options])).await?;
                Ok(js.undefined())
            }
            "loadRuntime" | "loadReference" => self.load_runtime(scope, name == "loadReference", &options).await,
            "loadLegacy" => {
                let loaded = scope
                    .wait_result(catalog.hook("loadLegacyEntry", &[self.get("id")?, entry, options]))
                    .await?;
                self.set("skill", loaded)
            }
            "loadSkill" => {
                let loaded = scope
                    .wait_result(catalog.owner("load", &[self.get("id")?, options]))
                    .await?;
                self.set("skill", loaded.clone())?;
                Ok(js.boolean(!js.is_undefined(&loaded)))
            }
            "readRuntime" => {
                let path = self.get("extra")?;
                let raw = scope
                    .wait_result(js.call(
                        &js.get(&entry, "runtimeProvider")?,
                        "readResource",
                        &[
                            js.get(&entry, "reference")?,
                            path.clone(),
                            catalog.runtime_options(&options)?,
                        ],
                    ))
                    .await?;
                self.set("content", catalog.hook("validateResourceContent", &[raw, path])?)
            }
            "readLegacy" => {
                let content = scope
                    .wait_result(catalog.hook("readLegacyResource", &[entry, self.get("extra")?, options]))
                    .await?;
                self.set("content", content)
            }
            _ => Err(js.error("Error", "Unexpected asynchronous catalog effect")),
        }
    }

    async fn load_runtime(&self, scope: &Scope<J>, restoring: bool, options: &J::Value) -> JsResult<J> {
        let catalog = &self.catalog;
        let js = catalog.js;
        let (provider, reference) = if restoring {
            (
                self.get("provider")?,
                catalog.hook("referenceOnly", &[self.get("reference")?])?,
            )
        } else {
            let entry = self.get("entry")?;
            (js.get(&entry, "runtimeProvider")?, js.get(&entry, "reference")?)
        };
        let input = scope
            .wait_result(js.call(&provider, "load", &[reference, catalog.runtime_options(options)?]))
            .await?;
        throw_if_aborted(js, &js.get(options, "signal")?)?;
        self.set("input", input.clone())?;
        Ok(js.boolean(!js.is_undefined(&input)))
    }

    fn needs_discovery(&self) -> JsResult<J> {
        let js = self.catalog.js;
        if !js.is_undefined(&self.catalog.get("allowed")?) {
            return Ok(js.boolean(true));
        }
        for source in js.elements(&self.catalog.get("sources")?)? {
            if js.equal(&js.get(&source, "kind")?, &js.string("skill-provider")) {
                return Ok(js.boolean(true));
            }
        }
        Ok(js.boolean(false))
    }

    fn activate(&self) -> JsResult<J> {
        let catalog = &self.catalog;
        let js = catalog.js;
        let id = self.get("id")?;
        let skill = self.get("skill")?;
        catalog.map("activated", "set", &[id.clone(), js.get(&skill, "resourceManifest")?])?;
        let current = self.get("current")?;
        if defined(js, &current, "reference")? {
            let reference = overlay(js, js.get(&current, "reference")?, &[])?;
            if defined(js, &skill, "resourceBase")? {
                let base = overlay(js, js.get(&skill, "resourceBase")?, &[])?;
                js.set(&reference, "resourceBase", &catalog.freeze(base)?)?;
            }
            catalog.map("references", "set", &[id, catalog.freeze(reference)?])?;
        }
        Ok(js.undefined())
    }

    fn resource_entry(&self) -> JsResult<J> {
        let catalog = &self.catalog;
        let js = catalog.js;
        let entry = self.entry()?;
        let manifest = catalog.map("activated", "get", &[self.get("id")?])?;
        let skill = js.opt_get(&entry, "direct")?;
        self.set("entry", entry.clone())?;
        self.set("manifest", manifest.clone())?;
        self.set("skill", skill.clone())?;
        js.record(&[
            ("hasDirect", js.boolean(!js.is_undefined(&skill))),
            ("hasManifest", js.boolean(!js.is_undefined(&manifest))),
            (
                "hasLegacyReader",
                js.boolean(defined(js, &js.opt_get(&entry, "provider")?, "readResource")?),
            ),
            ("runtime", js.boolean(self.is_runtime(&entry)?)),
            (
                "hasRuntimeReader",
                js.boolean(defined(js, &js.opt_get(&entry, "runtimeProvider")?, "readResource")?),
            ),
        ])
    }

    fn advertised(&self) -> JsResult<J> {
        let js = self.catalog.js;
        let manifest = js.opt_get(&self.get("skill")?, "resourceManifest")?;
        let manifest = if js.nullish(&manifest) {
            self.get("manifest")?
        } else {
            manifest
        };
        if js.nullish(&manifest) {
            return Ok(js.boolean(false));
        }
        let path = self.get("extra")?;
        let matches =
            js.function(move |[resource, _, _]| Ok(js.boolean(js.equal(&js.get(&resource, "path")?, &path))))?;
        let result = js.call(&manifest, "some", &[matches])?;
        Ok(if js.nullish(&result) { js.boolean(false) } else { result })
    }

    fn embedded(&self) -> JsResult<J> {
        let js = self.catalog.js;
        let skill = self.get("skill")?;
        let content = if js.nullish(&skill) {
            js.undefined()
        } else {
            // Reflect.get preserves the original UTF-16 path.
            js.call(
                &js.global_value("Reflect")?,
                "get",
                &[js.get(&skill, "resources")?, self.get("extra")?],
            )?
        };
        self.set("content", content.clone())?;
        Ok(js.boolean(!js.is_undefined(&content)))
    }

    fn reference_error(&self, name: &str) -> JsResult<J> {
        Err(self.catalog.js.throw(self.catalog.hook(name, &[])?))
    }

    fn resolve_runtime(&self, entry: J::Value) -> JsResult<J> {
        let catalog = &self.catalog;
        let js = catalog.js;
        let reference = js.get(&entry, "reference")?;
        if js.is_undefined(&reference) {
            return self.reference_error("referenceInvalid");
        }
        let input = self.get("input")?;
        let options = overlay(js, input.clone(), &[])?;
        for name in ["id", "source", "provider"] {
            js.set(&options, name, &js.get(&reference, name)?)?;
        }
        js.set(
            &options,
            "invocation",
            &js.get(&js.get(&entry, "summary")?, "invocation")?,
        )?;
        let resolved = catalog.hook("defineSkill", &[options])?;
        if !js.equal(&js.get(&input, "id")?, &js.get(&reference, "id")?) {
            return self.reference_error("referenceUnavailable");
        }
        Ok(resolved)
    }

    fn resolve_reference(&self) -> JsResult<J> {
        let catalog = &self.catalog;
        let reference = self.get("reference")?;
        let entry = catalog.js.record(&[
            (
                "summary",
                catalog.hook("summaryFromReferenceInput", &[self.get("input")?, reference.clone()])?,
            ),
            ("runtimeProvider", self.get("provider")?),
            ("reference", catalog.hook("referenceOnly", &[reference])?),
        ])?;
        self.set("entry", entry.clone())?;
        self.set("skill", self.resolve_runtime(entry)?)
    }

    fn publish_reference(&self) -> JsResult<J> {
        let catalog = &self.catalog;
        let js = catalog.js;
        let reference = self.get("reference")?;
        let entries = catalog.get("entries")?;
        js.call(&entries, "set", &[js.get(&reference, "id")?, self.get("entry")?])?;
        catalog.set("visible", &catalog.hook("freezeSummaries", &[entries])?)?;
        catalog.map(
            "activated",
            "set",
            &[
                js.get(&reference, "id")?,
                js.get(&self.get("skill")?, "resourceManifest")?,
            ],
        )?;
        catalog.map("references", "set", &[js.get(&reference, "id")?, reference])?;
        Ok(js.undefined())
    }
}
