//! Member slots of one managed team. JS collections hold the user objects, so
//! the collector sees them. The port driver installs the active generation.
use super::{Js, JsResult, Live, Team, from_ref};
use crate::js_glue::iterable;
use crate::js_glue::promise::Deferred;
use crate::team::teardown::{MemberEnd, TeamClose};

impl<J: Js> Team<J> {
    pub(super) fn open_state(&self, binding: J::Value, [shared, previous, delivery]: [J::Value; 3]) -> JsResult<J> {
        let js = self.js;
        let state = self.host("teamCollections", &[])?;
        let [lead_name, lead, mode, mail, close] =
            js.read_slots(&binding, ["leadName", "lead", "delivery", "mail", "closeTimeoutMs"])?;
        js.extend(
            &state,
            &[
                ("binding", binding),
                ("shared", shared),
                ("previous", previous),
                ("delivery", delivery),
                ("leadName", lead_name),
                ("leadId", lead),
                ("deliveryMode", mode),
                ("mail", mail),
                ("closeTimeoutMs", close),
            ],
        )?;
        Ok(state)
    }
    /// Bound callbacks lose their name and arity. The list gives both, as
    /// `name:length` pairs.
    pub(super) fn describe(&self, actions: J::Value, signatures: &str) -> JsResult<J> {
        self.host("describeMethods", &[actions, self.js.string(signatures)])
    }
}

impl<J: Js> Live<J> {
    pub(super) fn notify_change(&self) -> JsResult<J, ()> {
        let js = self.team.js;
        let resolve = self.get("changed")?;
        if !js.is_undefined(&resolve) {
            self.put("changed", js.undefined())?;
            self.put("change", js.undefined())?;
            js.invoke(&resolve, &js.undefined(), &[])?;
        }
        Ok(())
    }
    pub(super) fn next_change(&self) -> JsResult<J> {
        let js = self.team.js;
        let promise = self.get("change")?;
        if !js.is_undefined(&promise) {
            return Ok(promise);
        }
        let next = Deferred::new(js)?;
        self.put("changed", next.resolve)?;
        self.put("change", next.promise.clone())?;
        Ok(next.promise)
    }
    pub(super) fn forget(&self, a: &[J::Value]) -> JsResult<J> {
        self.notify_change()?;
        let end = self.end_member(a)?;
        if !self.team.js.is_undefined(&end) {
            self.ignore(&end)?;
        }
        self.method("capabilities", "delete", &[self.arg(a, 0)])?;
        self.empty()
    }
    pub(super) fn slot(&self, id: &J::Value) -> JsResult<J> {
        self.method("capabilities", "get", from_ref(id))
    }
    pub(super) fn pending(&self, id: &J::Value) -> JsResult<J> {
        self.team.js.opt_get_static(&self.slot(id)?, "pending")
    }
    pub(super) fn name_of(&self, id: &J::Value) -> JsResult<J> {
        let js = self.team.js;
        let slot = self.slot(id)?;
        if js.is_undefined(&slot) {
            return Ok(slot);
        }
        js.get_static(&js.get_static(&slot, "worker")?, "name")
    }
    /// The current members of a JS collection, in insertion order.
    pub(super) fn spread(&self, source: &J::Value) -> JsResult<J, Vec<J::Value>> {
        let js = self.team.js;
        js.elements(&js.call_static(&js.global_value("Array")?, "from", from_ref(source))?)
    }
    pub(super) fn all_pending(&self) -> JsResult<J, Vec<J::Value>> {
        let slots = self.spread(&self.method("capabilities", "values", &[])?)?;
        slots
            .iter()
            .map(|slot| self.team.js.get_static(slot, "pending"))
            .collect()
    }
    /// Whether a member started new work after the snapshot was taken.
    pub(super) fn has_new_work(&self, snapshot: &[J::Value]) -> JsResult<J, bool> {
        let js = self.team.js;
        let current = self.all_pending()?;
        Ok(current.iter().enumerate().any(|(index, pending)| {
            let same = |old: &J::Value| js.equal(old, pending);
            !snapshot.get(index).is_some_and(same) && !snapshot.iter().any(same)
        }))
    }
    /// Join the given tasks with every control operation still running.
    pub(super) fn settle(&self, mut tasks: Vec<J::Value>) -> JsResult<J> {
        tasks.extend(self.spread(&self.get("controls")?)?);
        self.all("allSettled", self.team.js.array(&tasks)?)
    }
    // A detached worker still belongs to the managed roster after the control plane closes.
    pub(super) fn detached_rows(&self) -> JsResult<J> {
        let js = self.team.js;
        if !js.truthy(&self.get("hasDetached")?) {
            return js.get_static(&self.get("binding")?, "emptyView");
        }
        let names = js.new_instance("Map", &[])?;
        iterable::for_each(js, &self.method("capabilities", "keys", &[])?, |id| {
            if let MemberEnd::Keep(status) = self.member_end(&id)? {
                js.call_static(&names, "set", &[self.name_of(&id)?, js.string(status)])?;
            }
            Ok(())
        })?;
        let mut rows = Vec::new();
        for row in js.elements(&js.parse(self.method("team", "workers", &[])?)?)? {
            let status = js.call_static(&names, "get", &[js.get_static(&row, "name")?])?;
            if !js.is_undefined(&status) {
                js.set_static(&row, "status", &status)?;
                rows.push(row);
            }
        }
        js.stringify(js.array(&rows)?)
    }
    fn member_end(&self, id: &J::Value) -> JsResult<J, MemberEnd> {
        let js = self.team.js;
        Ok(TeamClose::member(
            js.truthy(&js.get_static(&self.slot(id)?, "transferred")?),
        ))
    }

    pub(super) fn end_all(&self) -> JsResult<J> {
        let js = self.team.js;
        let mut tasks = Vec::new();
        iterable::for_each(js, &self.method("capabilities", "keys", &[])?, |id| {
            if matches!(self.member_end(&id)?, MemberEnd::EndLifecycle) {
                tasks.push(self.end_member(&[id])?);
            }
            Ok(())
        })?;
        self.all("allSettled", js.array(&tasks)?)
    }
}
