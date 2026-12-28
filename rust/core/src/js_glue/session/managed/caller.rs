//! Keep application definitions on the JS member. Only schemas and dispatch flags cross the wire.
use super::{Js, JsResult, Live};

impl<J: Js> Live<J> {
    pub(super) fn capture_team_methods(&self, tools: bool, prompt: bool) -> JsResult<J, ()> {
        let js = self.team.js;
        let legacy = js.equal(&self.field("options", "modelToolSurface")?, &js.string("legacy"));
        if tools {
            self.read_wait_timeout()?;
        }
        if tools || legacy && prompt {
            self.put("callerTeam", js.boolean(true))?;
            self.put("callerTools", js.boolean(tools))?;
            self.put("callerPrompt", js.boolean(legacy && prompt))?;
            self.put("legacyTools", js.boolean(legacy))?;
        }
        Ok(())
    }

    fn read_wait_timeout(&self) -> JsResult<J, ()> {
        let js = self.team.js;
        let entries = self.method("surface", "toolsFor", &[self.get("leadName")?])?;
        let wait = js.string("wait_agents");
        for entry in js.elements(&entries)? {
            if js.equal(&js.get_static(&entry, "name")?, &wait) {
                js.get_static(&entry, "timeoutMs")?;
                return Ok(());
            }
        }
        Err(js.error("TypeError", "Cannot read properties of undefined (reading 'timeoutMs')"))
    }

    pub(super) fn caller_transport(&self, worker: &J::Value, active: J::Value) -> JsResult<J> {
        let js = self.team.js;
        if !js.truthy(&self.get("callerTeam")?) || !js.truthy(&self.get("legacyTools")?) {
            return Ok(active);
        }
        let name = js.get_static(&js.get_static(worker, "worker")?, "name")?;
        let access = js.text(&self.plan("workerTools")?);
        let caller = self.caller_catalog(&name, access.as_deref().unwrap_or("reporting"))?;
        let port = js.call_static(&js.global_value("Object")?, "create", &[active])?;
        js.set_static(&port, "caller", &caller)?;
        Ok(port)
    }

    pub(super) fn caller_catalog(&self, name: &J::Value, access: &str) -> JsResult<J> {
        let js = self.team.js;
        let caller = js.object()?;
        if js.truthy(&self.get("callerPrompt")?) {
            let prompt = self.method("surface", "instructionsFor", std::slice::from_ref(name))?;
            js.set_static(&caller, "prompt", &prompt)?;
        }
        if !js.truthy(&self.get("callerTools")?) || access == "disabled" {
            return Ok(caller);
        }
        let tools = self.method("surface", "toolsFor", &[name.clone(), js.string(access)])?;
        let issued = self.field("grants", "issued")?;
        let legacy = js.truthy(&self.get("legacyTools")?);
        let mut schemas = Vec::new();
        let mut callbacks = Vec::new();
        let mut changed = false;
        for tool in js.elements(&tools)? {
            let [name, description, parameters] = js.read_slots(&tool, ["name", "description", "parameters"])?;
            let original = js.call_static(&issued, "has", std::slice::from_ref(&tool))?;
            let hosted = !js.truthy(&original);
            if !legacy && !matches!(js.text(&name).as_deref(), Some("wait_agents" | "get_agent_result")) {
                continue;
            }
            if hosted {
                callbacks.push(self.caller_definition(tool, legacy, &name)?);
            }
            changed |= hosted;
            let schema =
                js.record_static(&[("name", name), ("description", description), ("parameters", parameters)])?;
            schemas.push(js.record_static(&[("schema", schema), ("hosted", js.boolean(hosted))])?);
        }
        if legacy || changed {
            js.set_static(&caller, "schemas", &js.array(&schemas)?)?;
            js.set_static(&caller, "tools", &js.array(&callbacks)?)?;
        }
        Ok(caller)
    }
}

impl<J: Js> Live<J> {
    fn caller_definition(&self, tool: J::Value, legacy: bool, name: &J::Value) -> JsResult<J> {
        let js = self.team.js;
        if legacy || !js.equal(name, &js.string("wait_agents")) {
            return Ok(tool);
        }
        let definition = js.call_static(&js.global_value("Object")?, "assign", &[js.object()?, tool])?;
        js.set_static(&definition, "execute", &self.bind(&[], Self::custom_wait)?)?;
        Ok(definition)
    }

    fn worker_names(&self) -> JsResult<J> {
        let js = self.team.js;
        let mut names = Vec::new();
        for row in js.elements(&self.method("surface", "members", &[])?)? {
            let name = js.get_static(&row, "name")?;
            if !js.nullish(&self.method("team", "workerAt", std::slice::from_ref(&name))?) {
                names.push(name);
            }
        }
        js.array(&names)
    }

    fn wait_input(&self, input: J::Value) -> JsResult<J> {
        let js = self.team.js;
        let targets = js.get_static(&input, "targets")?;
        let targets = if js.is_undefined(&targets) {
            self.worker_names()?
        } else {
            targets
        };
        for target in js.elements(&targets)? {
            if js.nullish(&self.method("team", "workerAt", std::slice::from_ref(&target))?) {
                let name = js.text(&target).unwrap_or_default();
                return Err(js.error("Error", &format!("unknown worker '{name}'")));
            }
        }
        let timeout = js.get_static(&input, "timeout_ms")?;
        let timeout = if js.nullish(&timeout) {
            js.get_static(&input, "timeoutMs")?
        } else {
            timeout
        };
        js.record_static(&[("targets", targets), ("timeoutMs", timeout)])
    }

    fn custom_wait(&self, args: &[J::Value]) -> JsResult<J> {
        let js = self.team.js;
        let input = self.wait_input(self.arg(args, 0))?;
        if !js.truthy(&js.get_static(&js.get_static(&input, "targets")?, "length")?) {
            return js.record_static(&[("results", js.array(&[])?), ("timed_out", js.boolean(false))]);
        }
        let tools = self.method(
            "surface",
            "toolsFor",
            &[self.get("leadName")?, js.string("full"), self.bind(&[], Self::idle)?],
        )?;
        for tool in js.elements(&tools)? {
            if js.equal(&js.get_static(&tool, "name")?, &js.string("wait_agents")) {
                let value = js.call_static(&tool, "execute", &[input, self.arg(args, 1)])?;
                let pending = js.call_static(&js.global_value("Promise")?, "resolve", &[value])?;
                let settled = js.entry("callerWaitResult", |js, [value, _, _]| wait_result(js, value))?;
                return js.call_static(&pending, "then", &[settled]);
            }
        }
        Err(js.error("TypeError", "Missing wait_agents tool"))
    }
}

fn wait_result<J: Js>(js: J, value: J::Value) -> JsResult<J> {
    use crate::js_glue::leaf_effect::{decode, encode};
    use crate::team::settlement_queue::lean_row;
    let [rows, timeout, interrupted] = js.read_slots(&value, ["results", "timedOut", "interrupted"])?;
    if !js.is_array(&rows)? {
        return Err(js.error("TypeError", "wait_agents results must be an array"));
    }
    let results = js
        .elements(&rows)?
        .into_iter()
        .map(|row| decode(js, &lean_row(&encode(js, row)?)))
        .collect::<Result<Vec<_>, _>>()?;
    let result = js.record_static(&[("results", js.array(&results)?), ("timed_out", timeout)])?;
    if js.truthy(&interrupted) {
        js.set_static(&result, "interrupted", &js.boolean(true))?;
    }
    Ok(result)
}
