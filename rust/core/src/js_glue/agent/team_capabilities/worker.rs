use super::{Js, JsResult, bind_callback, code, depth, indexed, iterable, list, names, policy};

pub(super) fn tools<J: Js>(
    js: J,
    hooks: &J::Value,
    [options, supplied, definition, role]: [J::Value; 4],
) -> JsResult<J> {
    let lead = js.get(&options, "leadSessionOptions")?;
    let lead = if js.nullish(&lead) { js.object()? } else { lead };
    let facts = facts(js, &options, &supplied, &role)?;
    let state = js.record(&[
        ("options", options),
        ("supplied", supplied),
        ("definition", definition.clone()),
        ("lead", lead),
        ("hooks", hooks.clone()),
        ("inherited", js.array(&[])?),
        ("selected", js.array(&[])?),
    ])?;
    let effect = bind_callback(js, &state, move |[state, effect, value]| {
        Worker { js, state }.effect(&js.text(&effect).unwrap_or_default(), value)
    })?;
    let op = if js.truthy(&definition) {
        "cap.worker"
    } else {
        "cap.assert"
    };
    let indices = policy(js, hooks, op, [facts, effect])?;
    let registry = js.construct(&js.get(hooks, "ToolRegistry")?, &[])?;
    if !js.nullish(&indices) {
        let selected = js.get(&state, "selected")?;
        for index in js.elements(&indices)? {
            js.call(&registry, "register", &[indexed(js, &selected, index)?])?;
        }
    }
    Ok(registry)
}

fn facts<J: Js>(js: J, options: &J::Value, supplied: &J::Value, role: &J::Value) -> JsResult<J> {
    let facts = depth(js, options)?;
    let own =
        !js.is_undefined(&js.get(options, "workerFactory")?) || !js.is_undefined(&js.get(options, "workerTemplate")?);
    for (name, value) in [
        ("own", js.boolean(own)),
        (
            "factory",
            js.boolean(!js.is_undefined(&js.get(options, "workerSessionOptionsFactory")?)),
        ),
        (
            "override",
            js.boolean(!js.is_undefined(&js.opt_get(supplied, "tools")?)),
        ),
        (
            "inherit",
            js.boolean(!js.equal(&js.get(options, "inheritLeadTools")?, &js.boolean(false))),
        ),
        (
            "noCode",
            js.boolean(js.equal(&js.opt_get(supplied, "experimentalCodeMode")?, &js.boolean(false))),
        ),
        ("allowed", js.opt_get(role, "tools")?),
        ("excluded", js.get(options, "leadOnlyTools")?),
    ] {
        js.set(&facts, name, &value)?;
    }
    Ok(facts)
}

struct Worker<J: Js> {
    js: J,
    state: J::Value,
}

impl<J: Js> Worker<J> {
    fn get(&self, field: &str) -> JsResult<J> {
        self.js.get(&self.state, field)
    }

    fn effect(&self, effect: &str, value: J::Value) -> JsResult<J> {
        let js = self.js;
        let options = self.get("options")?;
        let supplied = self.get("supplied")?;
        let lead = self.get("lead")?;
        let hooks = self.get("hooks")?;
        match effect {
            "override" => self.selected(list(js, &hooks, js.opt_get(&supplied, "tools")?)?),
            "definition" => self.selected(js.get(&self.get("definition")?, "tools")?),
            "inherit" => {
                let mut tools = iterable(js, js.get(&js.get(&options, "lead")?, "tools")?)?;
                tools.extend(iterable(js, list(js, &hooks, js.get(&lead, "tools")?)?)?);
                let tools = js.array(&tools)?;
                js.set(&self.state, "tools", &tools)?;
                js.set(&self.state, "selected", &self.get("inherited")?)?;
                names(js, &tools)
            }
            "awaitsPerson" => {
                let tool = indexed(js, &self.get("tools")?, value)?;
                Ok(js.boolean(js.equal(&js.get(&tool, "awaitsPerson")?, &js.boolean(true))))
            }
            "select" => js.call(
                &self.get("inherited")?,
                "push",
                &[indexed(js, &self.get("tools")?, value)?],
            ),
            "code" => Ok(js.boolean(js.truthy(&code(js, &hooks, &options)?))),
            "interceptors" => {
                let length = js.opt_get(&js.get(&lead, "interceptors")?, "length")?;
                Ok(js.boolean(
                    js.truthy(&length)
                        && !js.equal(&js.opt_get(&supplied, "interceptors")?, &js.get(&lead, "interceptors")?),
                ))
            }
            "approvals" => Ok(js.boolean(
                !js.is_undefined(&js.get(&lead, "approvals")?)
                    && !js.equal(&js.opt_get(&supplied, "approvals")?, &js.get(&lead, "approvals")?),
            )),
            "hooks" => self.lifecycle(&options, &supplied, &lead),
            _ => Ok(js.undefined()),
        }
    }

    fn selected(&self, tools: J::Value) -> JsResult<J> {
        self.js.set(&self.state, "selected", &tools)?;
        names(self.js, &tools)
    }

    fn lifecycle(&self, options: &J::Value, supplied: &J::Value, lead: &J::Value) -> JsResult<J> {
        let js = self.js;
        let mut offered = sources(js, js.get(options, "lifecycleHooks")?)?;
        offered.extend(sources(js, js.opt_get(supplied, "lifecycleHooks")?)?);
        let offered = js.array(&offered)?;
        for config in sources(js, js.get(lead, "lifecycleHooks")?)? {
            if js.truthy(&js.call(&offered, "includes", std::slice::from_ref(&config))?) {
                continue;
            }
            if guarded(js, &config)? {
                return Ok(js.boolean(true));
            }
        }
        Ok(js.boolean(false))
    }
}

fn sources<J: Js>(js: J, source: J::Value) -> JsResult<J, Vec<J::Value>> {
    if js.is_undefined(&source) {
        Ok(Vec::new())
    } else if js.is_array(&source)? {
        iterable(js, source)
    } else {
        Ok(vec![source])
    }
}

fn guarded<J: Js>(js: J, config: &J::Value) -> JsResult<J, bool> {
    let groups = ["PreToolUse", "PermissionRequest", "PostToolUse", "PostToolBatch"].map(|key| js.get(config, key));
    let groups = groups.into_iter().collect::<JsResult<J, Vec<_>>>()?;
    let sync = js.function(move |[hook, _, _]| Ok(js.boolean(!js.truthy(&js.get(&hook, "async")?))))?;
    for group in groups {
        if js.truthy(&js.opt_call(&group, "some", std::slice::from_ref(&sync))?) {
            return Ok(true);
        }
    }
    Ok(false)
}
