//! Preserve original session handles until a managed owner takes over the roster.
//! Publish changes only after the public operation has returned successfully.
use super::{Js, JsResult, Team};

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
    pub(super) fn retain_receiver(&self, method: &str, args: &J::Value) -> JsResult<J, ()> {
        let js = self.js;
        let owner = &self.instance;
        let pending = || js.get_static(&self.hooks, "pending");
        let attachments = || js.get_static(&self.hooks, "attachments");
        let key = std::slice::from_ref(owner);
        match method {
            "init" => {
                let options = js.get(args, "2")?;
                let options = if js.nullish(&options) { js.object()? } else { options };
                js.call(&pending()?, "set", &[owner.clone(), options])?;
            }
            "attach" if js.truthy(&js.call(&pending()?, "has", key)?) => {
                let table = attachments()?;
                let mut sessions = js.call(&table, "get", key)?;
                if js.is_undefined(&sessions) {
                    sessions = js.construct(&js.global_value("Map")?, &[])?;
                }
                let session = js.get(args, "2")?;
                let options = js.get(args, "3")?;
                let supplied = js.opt_get(&options, "name")?;
                let name = if js.nullish(&supplied) {
                    js.get_static(&js.get_static(&session, "definition")?, "id")?
                } else {
                    supplied
                };
                let row = if js.is_undefined(&options) {
                    js.array(&[session])?
                } else {
                    js.array(&[session, options])?
                };
                js.call(&sessions, "set", &[name, row])?;
                js.call(&table, "set", &[owner.clone(), sessions])?;
            }
            "detach" => {
                let sessions = js.call(&attachments()?, "get", key)?;
                if !js.is_undefined(&sessions) {
                    js.call(&sessions, "delete", &[js.get(args, "2")?])?;
                }
            }
            "linkAgent" | "dispose" => {
                js.call(&pending()?, "delete", key)?;
            }
            _ => {}
        }
        Ok(())
    }
}
