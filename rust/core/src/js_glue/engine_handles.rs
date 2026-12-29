//! A session can end while a program is still returning its last receipt.
//! Keep the borrow count on the binding shared by those callbacks.
use super::{Js, JsResult, Type};

fn children<J: Js>(js: J, engine: &J::Value) -> JsResult<J, f64> {
    Ok(js
        .numeric(&js.get_static(engine, "programChildren")?)
        .unwrap_or_default())
}

pub(super) fn borrow_child<J: Js>(js: J, port: &J::Value) -> JsResult<J, ()> {
    if cfg!(target_arch = "wasm32") {
        let engine = js.get_static(port, "binding")?;
        js.set_static(&engine, "programChildren", &js.number(children(js, &engine)? + 1.))?;
    }
    Ok(())
}

pub(super) fn return_child<J: Js>(js: J, port: &J::Value) -> JsResult<J, ()> {
    if cfg!(target_arch = "wasm32") {
        let engine = js.get_static(port, "binding")?;
        let left = children(js, &engine)? - 1.;
        js.set_static(&engine, "programChildren", &js.number(left))?;
        if left == 0. && js.truthy(&js.get_static(&engine, "releasePending")?) {
            release(js, &engine)?;
        }
    }
    Ok(())
}

pub(super) fn release<J: Js>(js: J, engine: &J::Value) -> JsResult<J, ()> {
    if !cfg!(target_arch = "wasm32") {
        return js.opt_call(engine, "free", &[]).map(drop);
    }
    if js.nullish(engine) || js.truthy(&js.get_static(engine, "released")?) {
        return Ok(());
    }
    if children(js, engine)? > 0. {
        return js.set_static(engine, "releasePending", &js.boolean(true));
    }
    js.set_static(engine, "released", &js.boolean(true))?;
    js.opt_call(engine, "free", &[])?;
    Ok(())
}

// wasm-bindgen selects finalizers once when the module loads.
pub(super) fn manual<J: Js>(js: J) -> JsResult<J, bool> {
    if !cfg!(target_arch = "wasm32") {
        return Ok(false);
    }
    thread_local! {
        static MANUAL: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
    }
    if let Some(manual) = MANUAL.get() {
        return Ok(manual);
    }
    let manual = js.type_of(&js.global_value("FinalizationRegistry")?) != Type::Function;
    MANUAL.set(Some(manual));
    Ok(manual)
}

pub(super) fn free_team<J: Js>(js: J, engine: &J::Value) -> JsResult<J, ()> {
    if manual(js)? {
        release(js, engine)?;
    }
    Ok(())
}

// A detached lead still drives the team queue. Without a finalizer, close
// and disposal each give up one owner. Reset transfers the lead's ownership.
pub(super) fn attach<J: Js>(js: J, state: &J::Value, transport: &J::Value) -> JsResult<J, ()> {
    if manual(js)? {
        let team = js.get_static(state, "engine")?;
        js.set_static(&js.get_static(transport, "engine")?, "driveOwner", &team)?;
    }
    Ok(())
}

pub(super) fn end_lead<J: Js>(js: J, engine: &J::Value, pair: &J::Value) -> JsResult<J, ()> {
    if manual(js)? && js.truthy(&js.get_static(pair, "closing")?) {
        let team = js.get_static(engine, "driveOwner")?;
        if !js.is_undefined(&team) {
            js.set_static(&team, "leadClosed", &js.boolean(true))?;
            if js.truthy(&js.get_static(&team, "disposed")?) {
                release(js, &team)?;
            }
        }
    }
    Ok(())
}

pub(super) fn dispose<J: Js>(js: J, state: &J::Value) -> JsResult<J, ()> {
    if manual(js)? {
        let team = &js.get_static(state, "engine")?;
        js.set_static(team, "disposed", &js.boolean(true))?;
        if js.truthy(&js.get_static(team, "leadClosed")?) {
            release(js, team)?;
        }
    }
    Ok(())
}

pub(super) fn mark_close<J: Js>(js: J, pair: &J::Value) -> JsResult<J, ()> {
    if manual(js)? {
        js.set_static(pair, "closing", &js.boolean(true))?;
    }
    Ok(())
}

// A lifecycle tracker deletes the entry on close even without weak references.
pub(super) fn session_reference<J: Js>(js: J, owner: &J::Value) -> JsResult<J> {
    if js.type_of(&js.global_value("WeakRef")?) == Type::Function {
        return js.new_instance("WeakRef", std::slice::from_ref(owner));
    }
    let prototype = js.get_static(&js.global_value("Object")?, "prototype")?;
    let identity = js.get_static(&prototype, "valueOf")?;
    js.record_static(&[("deref", js.bind_private(&identity, std::slice::from_ref(owner))?)])
}
