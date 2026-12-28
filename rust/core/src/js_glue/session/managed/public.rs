//! Explicit holds are distinct from the scheduler's admission promises.
use super::{Js, JsResult, Live, from_ref};

impl<J: Js> Live<J> {
    pub(super) fn public_methods(&self, surface: &J::Value, actions: &J::Value) -> JsResult<J> {
        let js = self.team.js;
        if js.is_undefined(&self.get("shared")?) {
            return js.get_static(actions, "snapshot");
        }
        let proto = js.get_static(&js.get_static(&self.team.host, "AgentTeam")?, "prototype")?;
        let changed = |key| -> JsResult<J, bool> {
            let method = js.get_static(surface, key)?;
            Ok(!js.equal(&method, &js.get_static(&proto, key)?) && !js.equal(&method, &js.get_static(actions, key)?))
        };
        if changed("whenIdle")? || changed("members")? {
            self.put("customIdle", js.boolean(true))?;
        }
        self.capture_team_methods(changed("toolsFor")?, changed("instructionsFor")?)?;
        if changed("snapshot")? {
            return self.bind(&[], |s, _| s.method("surface", "snapshot", &[]));
        }
        js.get_static(actions, "snapshot")
    }
    pub(super) fn public_idle(&self, signal: J::Value) -> JsResult<J> {
        let js = self.team.js;
        let rows = self.method("surface", "members", &[])?;
        let mut tasks = Vec::new();
        for row in js.elements(&rows)? {
            if js.equal(&js.get_static(&row, "kind")?, &js.string("local")) {
                let name = js.get_static(&row, "name")?;
                tasks.push(self.method("surface", "whenIdle", &[name, signal.clone()])?);
            }
        }
        let joined = self.all("all", js.array(&tasks)?)?;
        let finish = self.bind(&[signal], |s, a| s.method("synthesis", "whenQuiet", &[s.arg(a, 0)]))?;
        js.call_static(&joined, "then", &[finish])
    }
    pub(super) fn external_pending(&self, name: &J::Value) -> JsResult<J> {
        let map = self.get("userPending")?;
        if self.team.js.is_undefined(&map) {
            return Ok(map);
        }
        self.team.js.call_static(&map, "get", from_ref(name))
    }
    pub(super) fn set_pending(&self, name: J::Value, until: J::Value) -> JsResult<J, ()> {
        let js = self.team.js;
        if js.is_undefined(&self.get("userPending")?) {
            self.put("userPending", js.new_instance("Map", &[])?)?;
        }
        if js.is_undefined(&until) {
            self.method("userPending", "delete", &[name])?;
        } else {
            self.method("userPending", "set", &[name, until])?;
        }
        Ok(())
    }
    pub(super) fn pending_view(&self, rows: &J::Value) -> JsResult<J, ()> {
        let js = self.team.js;
        for row in js.elements(rows)? {
            let name = js.get_static(&row, "name")?;
            if !js.is_undefined(&self.external_pending(&name)?) && js.is_undefined(&js.get_static(&row, "error")?) {
                js.set_static(&row, "status", &js.string("pending"))?;
            }
        }
        Ok(())
    }
}
