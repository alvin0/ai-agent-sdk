use super::{Js, JsResult, argument, callback_with};
use crate::decision::default_plugin_target;
use std::slice::from_ref;

pub(super) fn define<J: Js>(js: J, kind: J::Value, options: J::Value, hooks: J::Value) -> JsResult<J> {
    let (default_id, default_route) = default_plugin_target(js.text(&kind).as_deref().unwrap_or_default());
    let adapter = js.invoke(&js.get(&hooks, "create")?, &js.undefined(), &[kind, options.clone()])?;
    let routes = js.get(&options, "routes")?;
    let routes = if js.nullish(&routes) {
        js.array(&[js.string(default_route)])?
    } else {
        crate::js_glue::iterable::collect(js, &routes)?
    };
    let routes = js.call(&js.global_value("Object")?, "freeze", from_ref(&routes))?;
    let id = js.get(&options, "id")?;
    let id = if js.nullish(&id) { js.string(default_id) } else { id };
    let state = js.record(&[("routes", routes.clone()), ("adapter", adapter)])?;
    let setup = callback_with(js, &state, |js, state, args| {
        let registration = js.call(
            &argument(js, args, 0),
            "registerAdapter",
            &[js.get(&state, "routes")?, js.get(&state, "adapter")?],
        )?;
        callback_with(js, &registration, |js, registration, _| {
            js.call(&registration, "dispose", &[])
        })
    })?;
    let definition = js.record(&[("id", id), ("routes", routes), ("setup", setup)])?;
    js.invoke(&js.get(&hooks, "define")?, &js.undefined(), &[definition])
}
