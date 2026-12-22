//! The live view follows the current control catalog, whereas a request
//! keeps its exact map and schema handles even if controls change mid-run.
use super::{Flow, Js, JsResult};
use std::slice::from_ref;

struct View<V> {
    source: V,
    allowed: V,
    controls: V,
}
impl<J: Js> Flow<J> {
    pub(super) fn team_catalog(&self, owner: J::Value, source: J::Value) -> JsResult<J> {
        let js = self.js;
        let catalog = self.map("attached", "get", &[owner])?;
        if js.is_undefined(&catalog) {
            return Ok(source);
        }
        let state = js.record(&[("catalog", catalog), ("source", source)])?;
        self.h("current", &[self.bind(&state, Self::read_catalog)?])
    }
    fn refresh_catalog(&self, catalog: &J::Value) -> JsResult<J> {
        let js = self.js;
        let encoded = js.invoke(&js.get(catalog, "entries")?, &js.undefined(), &[])?;
        let prior = js.get(catalog, "current")?;
        if js.equal(&encoded, &js.opt_get(&prior, "encoded")?) {
            return Ok(prior);
        }
        let view = self.h(
            "refresh",
            &[encoded, js.get(catalog, "execute")?, js.get(catalog, "progress")?],
        )?;
        js.set(catalog, "current", &view)?;
        Ok(view)
    }
    fn read_catalog(&self, state: &J::Value, args: &[J::Value]) -> JsResult<J> {
        let js = self.js;
        let [op, tail @ ..] = args else {
            return Err(js.error("TypeError", "Missing catalog operation"));
        };
        let catalog = js.get(state, "catalog")?;
        let mut source = js.get(state, "source")?;
        let allowed = js.get(&catalog, "allowed")?;
        let operation = js.text(op).unwrap_or_default();
        let controls = if js.is_undefined(&js.get(&catalog, "entries")?) {
            js.get(&catalog, "current")?
        } else {
            self.refresh_catalog(&catalog)?
        };
        if operation == "request" {
            // int32y run-team-catalog.ts:104
            let request = js.opt_call_labeled(
                &source,
                ("experimentalForRequest", "application?.experimentalForRequest"),
                tail,
            )?;
            if !js.nullish(&request) {
                source = request;
            }
            // A source may reenter the live view while choosing its request.
            let controls = js.get(&catalog, "current")?;
            let fixed = js.record(&[("current", controls.clone()), ("allowed", allowed.clone())])?;
            let state = js.record(&[("catalog", fixed), ("source", source.clone())])?;
            let view = View {
                source,
                allowed,
                controls,
            };
            let names = self.project_catalog(&view, false)?;
            let schemas = self.project_catalog(&view, true)?;
            return self.h("snapshot", &[self.bind(&state, Self::read_catalog)?, names, schemas]);
        }
        let view = View {
            source,
            allowed,
            controls,
        };
        match operation.as_str() {
            "names" | "schemas" => self.project_catalog(&view, operation == "schemas"),
            _ => self.lookup_control(view, &operation, tail),
        }
    }
    fn visible_controls(&self, allowed: &J::Value, names: J::Value) -> JsResult<J> {
        let js = self.js;
        self.h(
            "agentPolicy",
            &[js.string("teamPortFacadeCatalog"), js.array(&[allowed.clone(), names])?],
        )
    }
    fn project_catalog(&self, view: &View<J::Value>, schemas: bool) -> JsResult<J> {
        let js = self.js;
        let mut list = if js.nullish(&view.source) {
            js.undefined()
        } else {
            // int32y run-team-catalog.ts:80-81
            let member = if schemas {
                ("schemas", "source?.schemas")
            } else {
                ("names", "source?.names")
            };
            js.call_labeled(&view.source, member, &[])?
        };
        if js.nullish(&list) {
            list = js.array(&[])?;
        }
        if !js.is_undefined(&view.allowed) {
            let names = if schemas {
                self.h("schemaNames", from_ref(&list))?
            } else {
                list.clone()
            };
            let indices = self.visible_controls(&view.allowed, names)?;
            list = self.h("select", &[list, indices])?;
        }
        let controls = if schemas {
            js.get(&view.controls, "schemas")?
        } else {
            self.h("keys", &[js.get(&view.controls, "byName")?])?
        };
        self.h("project", &[list, controls])
    }
    fn lookup_control(&self, view: View<J::Value>, operation: &str, args: &[J::Value]) -> JsResult<J> {
        let js = self.js;
        let name = args.first().cloned().unwrap_or_else(|| js.undefined());
        let names = from_ref(&name);
        let accessible = js.is_undefined(&view.allowed)
            || !js
                .elements(&self.visible_controls(&view.allowed, js.array(names)?)?)?
                .is_empty();
        let found = if accessible && !js.nullish(&view.source) {
            // int32y run-team-catalog.ts:71,77,85
            let member = match operation {
                "get" => ("get", "application(...)?.get"),
                "has" => ("has", "application(...)?.has"),
                _ => ("has", "app?.has"),
            };
            js.call_labeled(&view.source, member, names)?
        } else {
            js.undefined()
        };
        let map = js.get(&view.controls, "byName")?;
        match operation {
            "get" if !js.nullish(&found) => Ok(found),
            "get" => js.call(&map, "get", names),
            "has" => {
                let control = js.call(&map, "has", names)?;
                Ok(js.boolean(js.equal(&found, &js.boolean(true)) || js.truthy(&control)))
            }
            _ => {
                let concurrent = !js.is_undefined(&js.opt_get(&js.call(&map, "get", names)?, "isConcurrencySafe")?);
                let mode = if concurrent { "parallel" } else { "exclusive" };
                if js.equal(&found, &js.boolean(true)) {
                    // int32y run-team-catalog.ts:87
                    js.call_labeled(&view.source, ("executionMode", "app.executionMode"), args)
                } else {
                    Ok(js.string(mode))
                }
            }
        }
    }
}
