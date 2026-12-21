use super::{Js, JsResult};
use crate::js_glue::{Type, callback::bind_callback};

pub(super) fn dispatch<J: Js>(js: J, args: J::Value, hooks: J::Value) -> JsResult<J> {
    let op = js.text(&js.get(&args, "0")?).unwrap_or_default();
    let first = js.get(&args, "1")?;
    match op.as_str() {
        "progressive" => progressive(js, &hooks, first),
        "history" => history(js, &hooks, first),
        "init" => {
            js.set(&first, "rust", &js.call(&hooks, "teamSurface", &[])?)?;
            Ok(js.undefined())
        }
        "filter" => {
            let surface = js.get(&first, "rust")?;
            let catalog = js.get(&args, "2")?;
            let lazy = progressive(js, &hooks, js.get(&args, "3")?)?;
            let prior = js.get(&args, "4")?;
            filter(js, &hooks, [surface, catalog, lazy, prior])
        }
        "lazy.disclose" => policy(js, &js.get(&first, "rust")?, &op, [js.undefined(), js.undefined()]),
        _ => guidance(js, &hooks, &op, [js.get(&first, "rust")?, js.get(&args, "2")?]),
    }
}

fn policy<J: Js>(js: J, surface: &J::Value, op: &str, [value, effect]: [J::Value; 2]) -> JsResult<J> {
    js.invoke(surface, &js.undefined(), &[js.string(op), value, effect])
}

fn progressive<J: Js>(js: J, hooks: &J::Value, options: J::Value) -> JsResult<J> {
    let facts = js.record(&[
        (
            "legacy",
            js.boolean(js.equal(&js.get(&options, "modelToolSurface")?, &js.string("legacy"))),
        ),
        (
            "eager",
            js.boolean(js.equal(&js.get(&options, "progressiveToolDisclosure")?, &js.boolean(false))),
        ),
        (
            "collaboration",
            js.boolean(js.truthy(&js.get(&options, "collaboration")?)),
        ),
    ])?;
    let data = js.record(&[("hooks", hooks.clone()), ("options", options)])?;
    let effect = bind_callback(js, &data, move |[data, _, _]| {
        js.call(
            &js.get(&data, "hooks")?,
            "atManagedDepthLimit",
            &[js.get(&data, "options")?],
        )
    })?;
    js.call(hooks, "policy", &[js.string("lazy.progressive"), facts, effect])
}

fn history<J: Js>(js: J, hooks: &J::Value, entries: J::Value) -> JsResult<J> {
    let length = js.get(&entries, "length")?;
    let effect = bind_callback(js, &entries, move |[entries, kind, index]| {
        let entry = js.call(&js.global_value("Reflect")?, "get", &[entries, index])?;
        let event = js.get(&entry, "event")?;
        let tag = js.get(&event, "kind")?;
        if js.equal(&kind, &js.string("event")) {
            return describe(js, &event, tag);
        }
        if !js.equal(&tag, &js.string("tool-result")) {
            return Ok(js.boolean(false));
        }
        let result = js.get(&event, "result")?;
        let failed = js.get(&result, "isError")?;
        if js.equal(&kind, &js.string("failed")) {
            return Ok(failed);
        }
        if js.truthy(&failed) {
            return Ok(js.boolean(false));
        }
        usable(js, js.opt_get(&js.get(&result, "value")?, "workers")?)
    })?;
    js.call(hooks, "policy", &[js.string("lazy.history"), length, effect])
}

fn describe<J: Js>(js: J, event: &J::Value, tag: J::Value) -> JsResult<J> {
    match js.text(&tag).as_deref() {
        Some("tool-call") => js.record(&[
            ("kind", tag),
            ("name", js.get(event, "name")?),
            ("callId", js.get(event, "callId")?),
        ]),
        Some("tool-result") => js.record(&[("kind", tag), ("callId", js.get(event, "callId")?)]),
        _ => Ok(js.null()),
    }
}

fn usable<J: Js>(js: J, workers: J::Value) -> JsResult<J> {
    if !js.is_array(&workers)? {
        return Ok(js.boolean(false));
    }
    let callback = js.function(move |[worker, _, _]| {
        if js.type_of(&worker) != Type::Object {
            return Ok(js.boolean(false));
        }
        let status = js.global_call("String", &[js.get(&worker, "status")?])?;
        Ok(js.boolean(matches!(
            js.text(&status).as_deref(),
            Some("queued" | "running" | "completed")
        )))
    })?;
    js.call(&workers, "some", &[callback])
}

fn guidance<J: Js>(js: J, hooks: &J::Value, op: &str, [surface, options]: [J::Value; 2]) -> JsResult<J> {
    let facts = js.record(&[(
        "disabled",
        js.boolean(js.equal(&js.get(&options, "progressUpdates")?, &js.boolean(false))),
    )])?;
    let data = js.record(&[("options", options), ("hooks", hooks.clone())])?;
    let effect = bind_callback(js, &data, move |[data, kind, _]| {
        let hooks = js.get(&data, "hooks")?;
        if js.equal(&kind, &js.string("progressive")) {
            progressive(js, &hooks, js.get(&data, "options")?)
        } else {
            js.get(&hooks, "DISCLOSED_TEAM_GUIDANCE")
        }
    })?;
    let result = policy(js, &surface, op, [facts, effect])?;
    Ok(if js.nullish(&result) { js.undefined() } else { result })
}

fn filter<J: Js>(js: J, hooks: &J::Value, [surface, catalog, lazy, prior]: [J::Value; 4]) -> JsResult<J> {
    let state = js.record(&[
        ("surface", surface),
        ("catalog", catalog),
        ("lazy", lazy),
        ("prior", prior),
        ("hooks", hooks.clone()),
    ])?;
    let result = js.object()?;
    for method in ["get", "has", "names", "schemas", "executionMode"] {
        let callback = bind_callback(js, &state, move |[state, name, args]| {
            Filter { js, state }.call(method, name, args)
        })?;
        js.set(&result, method, &callback)?;
    }
    Ok(result)
}

struct Filter<J: Js> {
    js: J,
    state: J::Value,
}

impl<J: Js> Filter<J> {
    fn get(&self, key: &str) -> JsResult<J> {
        self.js.get(&self.state, key)
    }

    fn call(&self, method: &str, name: J::Value, args: J::Value) -> JsResult<J> {
        let js = self.js;
        let catalog = self.get("catalog")?;
        if matches!(method, "names" | "schemas") {
            return self.order(method, &catalog);
        }
        let facts = js.record(&[("lazy", self.get("lazy")?), ("name", name.clone())])?;
        let visible = js.truthy(&policy(
            js,
            &self.get("surface")?,
            "lazy.visible",
            [facts, self.get("prior")?],
        )?);
        match method {
            "get" if visible => js.call(&catalog, "get", &[name]),
            "get" => Ok(js.undefined()),
            "has" if visible => js.call(&catalog, "has", &[name]),
            "has" => Ok(js.boolean(false)),
            _ => {
                let tool = if visible {
                    js.call(&catalog, "get", &[name])?
                } else {
                    js.undefined()
                };
                js.call(&self.get("hooks")?, "executionModeOf", &[tool, args])
            }
        }
    }

    fn order(&self, method: &str, catalog: &J::Value) -> JsResult<J> {
        let js = self.js;
        let values = js.call(catalog, method, &[])?;
        let names = if method == "schemas" {
            js.call(
                &values,
                "map",
                &[js.function(move |[tool, _, _]| js.get(&tool, "name"))?],
            )?
        } else {
            values.clone()
        };
        let facts = js.record(&[("lazy", self.get("lazy")?), ("names", names)])?;
        let order = policy(js, &self.get("surface")?, "lazy.order", [facts, self.get("prior")?])?;
        let selected = bind_callback(js, &values, move |[values, index, _]| {
            js.call(&js.global_value("Reflect")?, "get", &[values, index])
        })?;
        js.call(&order, "map", &[selected])
    }
}
