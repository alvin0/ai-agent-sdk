mod close;
mod startup;

use crate::js_glue::{
    Js, JsResult,
    callback::{bind_callback, callback_with},
    session::{freeze, property},
};

pub(in crate::js_glue) fn dispatch<J: Js>(js: J, name: &str, args: &J::Value) -> JsResult<J> {
    if name == "createCompositionOwner" {
        return startup::create(js, args);
    }
    let owner = js.get(args, "0")?;
    let input = js.get(args, "1")?;
    let hooks = js.get(args, "2")?;
    let runtime = Owner {
        js,
        state: js.record_static(&[("owner", owner.clone()), ("hooks", hooks)])?,
    };
    runtime.initialize(&input)?;
    for name in [
        "providers",
        "modelCatalog",
        "embeddingModel",
        "agent",
        "team",
        "logger",
        "diagnostics",
        "close",
    ] {
        let method = runtime.callback(move |runtime, args| runtime.method(name, args))?;
        property(js, &owner, name, ("value", method))?;
    }
    Ok(js.undefined())
}

struct Owner<J: Js> {
    js: J,
    state: J::Value,
}

impl<J: Js> Owner<J> {
    fn get(&self, key: &str) -> JsResult<J> {
        self.js.get(&self.state, key)
    }
    fn set(&self, key: &str, value: J::Value) -> JsResult<J, ()> {
        self.js.set(&self.state, key, &value)
    }

    fn call(&self, key: &str, method: &str, args: &[J::Value]) -> JsResult<J> {
        self.js.call(&self.get(key)?, method, args)
    }

    fn hook_value(&self, key: &str) -> JsResult<J> {
        self.js.get(&self.get("hooks")?, key)
    }

    fn hook(&self, key: &str, args: &[J::Value]) -> JsResult<J> {
        self.js.invoke(&self.hook_value(key)?, &self.js.undefined(), args)
    }

    fn construct(&self, key: &str, args: &[J::Value]) -> JsResult<J> {
        self.js.construct(&self.hook_value(key)?, args)
    }

    fn callback(&self, f: impl Fn(Self, &[J::Value]) -> JsResult<J> + 'static) -> JsResult<J> {
        callback_with(self.js, &self.state, move |js, state, args| f(Self { js, state }, args))
    }

    fn initialize(&self, input: &J::Value) -> JsResult<J, ()> {
        let js = self.js;
        let owner = self.get("owner")?;
        let lifecycles = self.construct("SessionLifecycleTracker", &[])?;
        self.set("sessionLifecycles", lifecycles.clone())?;
        js.set_static(&owner, "sessionLifecycles", &lifecycles)?;
        for key in [
            "registry",
            "operations",
            "resources",
            "observation",
            "resource",
            "selection",
            "embeddingRegistry",
        ] {
            let mut value = js.get(input, key)?;
            if key == "embeddingRegistry" && js.is_undefined(&value) {
                value = self.construct("EmbeddingRegistry", &[])?;
            }
            self.set(key, value.clone())?;
            js.set(&owner, key, &value)?;
        }
        for key in [
            "codeMode",
            "platform",
            "topology",
            "providersOwned",
            "exporters",
            "closeTimeoutMs",
        ] {
            self.set(key, js.get(input, key)?)?;
        }
        for key in ["teams", "closedTeams"] {
            let entries = js.array(&[])?;
            self.set(key, entries.clone())?;
            js.set(&owner, key, &entries)?;
        }
        let catalogs = self.construct(
            "RuntimeModelCatalog",
            &[
                js.record_static(&[
                    ("registry", self.get("registry")?),
                    ("operations", self.get("operations")?),
                    ("resources", self.get("resources")?),
                ])?,
                self.get("topology")?,
            ],
        )?;
        self.set("catalogs", catalogs)?;
        let embeddings = self.construct(
            "RuntimeEmbedding",
            &[js.record_static(&[
                ("registry", self.get("embeddingRegistry")?),
                ("operations", self.get("operations")?),
                ("observation", self.get("observation")?),
                ("resource", self.get("resource")?),
            ])?],
        )?;
        self.set("embeddings", embeddings)
    }

    fn method(&self, name: &str, args: &[J::Value]) -> JsResult<J> {
        let js = self.js;
        let arg = |index| args.get(index).cloned().unwrap_or_else(|| js.undefined());
        match name {
            "providers" => self.get("topology"),
            "modelCatalog" => self.call("catalogs", "get", &[arg(0), arg(1)]),
            "embeddingModel" => self.call("embeddings", "model", &[arg(0)]),
            "agent" => {
                self.call("operations", "assertActive", &[])?;
                let definition = self.hook(
                    "bindRuntimeAgentDefinition",
                    &[arg(0), self.get("selection")?, self.get("codeMode")?],
                )?;
                self.hook("createRuntimeAgent", &[self.get("owner")?, definition])
            }
            "team" => self.team(arg(0)),
            "logger" => self.call("observation", "logger", &[arg(0)]),
            "diagnostics" => self.call("observation", "diagnostics", &[]),
            _ => self.close(arg(0)),
        }
    }

    fn team(&self, input: J::Value) -> JsResult<J> {
        let js = self.js;
        let mut on_close = self.get("retireTeam")?;
        if js.is_undefined(&on_close) {
            on_close = bind_callback(js, &self.state, move |[state, registration, _]| {
                Self { js, state }.retire_team(registration)
            })?;
            self.set("retireTeam", on_close.clone())?;
        }
        let registration = self.hook("createRuntimeAgentTeam", &[self.get("owner")?, input, on_close])?;
        self.call("teams", "push", std::slice::from_ref(&registration))?;
        js.get(&registration, "view")
    }

    fn retire_team(&self, registration: J::Value) -> JsResult<J> {
        let js = self.js;
        let index = self.call("teams", "indexOf", std::slice::from_ref(&registration))?;
        if js.numeric(&index).is_some_and(|index| index >= 0.0) {
            self.call("teams", "splice", &[index, js.number(1.0)])?;
            let row = js.record_static(&[
                ("kind", js.string("agent-team")),
                ("id", js.get(&registration, "id")?),
                ("status", js.string("closed")),
            ])?;
            self.call("closedTeams", "push", &[freeze(js, row)?])?;
            let closed = js.get(&self.get("closedTeams")?, "length")?;
            if js.numeric(&closed).is_some_and(|count| count > 1024.0) {
                self.call("closedTeams", "shift", &[])?;
            }
        }
        Ok(js.undefined())
    }
}
