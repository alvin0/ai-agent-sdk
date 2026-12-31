//! Preserve original session handles until a managed owner takes over the roster.
//! Publish changes only after the public operation has returned successfully.
use super::{Js, JsResult, Team};
use crate::team::host_ports::Attachment;

impl<J: Js> Team<J> {
    pub(super) fn forward(&self, method: &str, args: &J::Value) -> JsResult<J, Option<J::Value>> {
        let js = self.js;
        let bound = js.call(
            &js.get(&self.hooks, "receivers")?,
            "get",
            std::slice::from_ref(&self.instance),
        )?;
        if js.is_undefined(&bound)
            || !js.truthy(&js.call(
                &js.global_value("Object")?,
                "hasOwn",
                &[bound.clone(), js.string(method)],
            )?)
        {
            return Ok(None);
        }
        let tail = js.call(args, "slice", &[js.number(2.)])?;
        js.call(&bound, method, &js.elements(&tail)?).map(Some)
    }
    fn handles(&self) -> JsResult<J> {
        let js = self.js;
        let table = js.get_static(&self.hooks, "attachments")?;
        let current = js.call_static(&table, "get", std::slice::from_ref(&self.instance))?;
        if !js.is_undefined(&current) {
            return Ok(current);
        }
        let sessions = js.new_instance("Map", &[])?;
        js.call_static(&table, "set", &[self.instance.clone(), sessions.clone()])?;
        Ok(sessions)
    }

    pub(super) fn link(&self, options: J::Value) -> JsResult<J> {
        let js = self.js;
        let release = self.part("roster", "linkAgent", std::slice::from_ref(&options))?;
        let handles = self.handles()?;
        let name = js.get_static(&options, "name")?;
        let token = js.object()?;
        let slot = js.record_static(&[("link", options), ("release", release), ("token", token.clone())])?;
        js.call_static(&handles, "set", &[name.clone(), slot])?;
        // The original unlink handle follows the transport when its owner changes.
        let unlink = js.function(move |[handles, name, token]| {
            let current = js.call_static(&handles, "get", std::slice::from_ref(&name))?;
            if js.equal(&js.opt_get_static(&current, "token")?, &token) {
                js.call_static(&current, "release", &[])?;
                js.call_static(&handles, "delete", &[name])?;
            }
            Ok(js.undefined())
        })?;
        js.bind_private(&unlink, &[js.undefined(), handles, name, token])
    }

    pub(super) fn retain_receiver(&self, method: &str, args: &J::Value) -> JsResult<J, ()> {
        let js = self.js;
        let owner = &self.instance;
        let pending = || js.get_static(&self.hooks, "pending");
        let attachments = || js.get_static(&self.hooks, "attachments");
        let key = std::slice::from_ref(owner);
        match Attachment::after(method, || js.call(&pending()?, "has", key).map(|v| js.truthy(&v)))? {
            Attachment::Initialize => {
                let options = js.get(args, "2")?;
                let options = if js.nullish(&options) { js.object()? } else { options };
                js.call(&pending()?, "set", &[owner.clone(), options])?;
            }
            Attachment::Retain => {
                let sessions = self.handles()?;
                let session = js.get(args, "2")?;
                let options = js.get(args, "3")?;
                let supplied = js.opt_get(&options, "name")?;
                let name = crate::team::Roster::member_name((!js.nullish(&supplied)).then_some(supplied), || {
                    js.get_static(&js.get_static(&session, "definition")?, "id")
                })?;
                let row = if js.is_undefined(&options) {
                    js.array(&[session])?
                } else {
                    js.array(&[session, options])?
                };
                js.call(&sessions, "set", &[name, row])?;
            }
            Attachment::Detach => {
                let sessions = js.call(&attachments()?, "get", key)?;
                if !js.is_undefined(&sessions) {
                    js.call(&sessions, "delete", &[js.get(args, "2")?])?;
                }
            }
            Attachment::Dispose => {
                js.call(&pending()?, "delete", key)?;
                let sessions = js.call_static(&attachments()?, "get", key)?;
                js.opt_call(&sessions, "clear", &[])?;
                js.call_static(&attachments()?, "delete", key)?;
            }
            Attachment::Ignore => {}
        }
        Ok(())
    }
}
