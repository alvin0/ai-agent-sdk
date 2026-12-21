//! Per-addon-environment roots. Only values obtained from the table (or
//! private functions made here) carry a family. User objects are never
//! recognized by shape or by comparing a user handle to a builtin.
use super::{Js, JsResult, Node, Type, Value, sys};
use napi::{JsValue, bindgen_prelude::Unknown};
use std::{
    cell::RefCell,
    collections::HashMap,
    rc::{Rc, Weak},
};

#[derive(Default)]
struct Table {
    diagnostic: RefCell<Option<Value>>,
    names: Rc<super::property::Names>,
    entries: ai_agent_sdk_core::js_glue::EntryCache<Value>,
    globals: HashMap<&'static str, Value>,
    members: HashMap<&'static str, HashMap<&'static str, Value>>,
    abandoned: RefCell<Vec<sys::napi_deferred>>,
}

thread_local! {
    // One weak lookup per isolate, no ownership past env teardown. Multiple
    // isolates can share a thread when using an embedded Node environment.
    static TABLES: RefCell<HashMap<sys::napi_env, Weak<Table>>> = RefCell::default();
}

// napi-derive registers module initializers only for loaded addons.
#[cfg(not(test))]
mod init;
impl Node {
    pub(super) fn diagnostic(self, install: Option<Value>) -> Option<Value> {
        let table = self.table()?;
        match install {
            Some(value) => table.diagnostic.replace(Some(value)),
            None => table.diagnostic.borrow().clone(),
        }
    }

    fn table(self) -> Option<Rc<Table>> {
        TABLES.with_borrow(|tables| tables.get(&self.0).and_then(Weak::upgrade))
    }

    pub(super) fn callback_state(self) -> (Option<Rc<super::property::Names>>, bool) {
        let Some(table) = self.table() else {
            return (None, false);
        };
        (Some(Rc::clone(&table.names)), !table.abandoned.borrow().is_empty())
    }

    pub(super) fn cached_entry(self, name: &'static str, entry: super::Entry<Self>) -> JsResult<Self> {
        let table = self
            .table()
            .ok_or_else(|| self.error("Error", "Missing JS intrinsics"))?;
        table.entries.get(self, name, entry)
    }

    pub(super) fn builtin(self, key: &str) -> Option<Value> {
        self.table()?.globals.get(key).cloned()
    }

    pub(super) fn member(self, owner: &str, key: &str) -> Option<Value> {
        self.table()?.members.get(owner)?.get(key).cloned()
    }

    pub(super) fn method(self, target: &Value, key: &str) -> Option<Value> {
        let Value::Root(root) = target else { return None };
        let owner = root.family.get()?;
        // Explicit, public JSON and Object.freeze calls can be instrumented
        // by the caller. Only private packet codecs use the captured pair.
        if owner == "JSON" || (owner == "Object" && key == "freeze") {
            return None;
        }
        self.member(owner, key)
    }

    pub(super) fn codec(self, key: &str, value: Value) -> JsResult<Self> {
        let function = self
            .member("JSON", key)
            .ok_or_else(|| self.error("TypeError", "Missing JSON codec"))?;
        self.invoke(&function, &Value::Undefined, &[value])
    }

    // Node supplies the complete argument slice. A single bound owner keeps
    // the owner -> method -> owner edge visible to V8, without an apply proxy
    // or a second closure. No napi_ref from a Rust closure back to its owner.
    pub(super) fn variadic_entry(
        self,
        data: &Value,
        slots: &[Value],
        callback: impl Fn(Self, Value, &[Value]) -> JsResult<Self> + 'static,
    ) -> JsResult<Self> {
        let env = self.env();
        let function = env.create_function_from_closure::<(), Unknown<'static>, _>("", move |ctx| {
            let (_, frame) = Self::enter(self.0);
            let invoke = || {
                let data = self.callback_argument(&ctx, 0)?;
                let args = (1..ctx.length())
                    .map(|index| self.callback_argument(&ctx, index))
                    .collect::<JsResult<Self, Vec<_>>>()?;
                callback(self, data, &args)
            };
            self.return_to_js(frame, invoke())
        })?;
        let target = self.make_callback(function.to_unknown().raw())?;
        let mut args = Vec::with_capacity(2 + slots.len());
        args.extend([Value::Undefined, data.clone()]);
        args.extend_from_slice(slots);
        self.call_static(&target, "bind", &args)
    }

    pub(super) fn make_callback(self, raw: sys::napi_value) -> JsResult<Self> {
        let result = self.local(raw, Some(Type::Function))?;
        if let Value::Root(root) = &result {
            root.family.set(Some("Function.prototype"));
        }
        Ok(result)
    }
}

// A pending operation may be dropped from a V8 finalizer. Never call JS
// there. At the next entry adopt a fresh, forever-pending Promise, releasing
// the Node resolver without completing an abandoned user-visible promise.
struct Deferred {
    handle: Option<sys::napi_deferred>,
    table: Weak<Table>,
}

impl Deferred {
    // Consume the guard itself. A closure referencing only handle.take()
    // captures a copy of the Copy field and drops the guard at construction.
    fn claim(mut self) -> Option<sys::napi_deferred> {
        self.handle.take()
    }
}

impl Drop for Deferred {
    fn drop(&mut self) {
        if let Some(handle) = self.handle.take()
            && let Some(table) = self.table.upgrade()
        {
            table.abandoned.borrow_mut().push(handle);
        }
    }
}

impl Node {
    pub(super) fn deferred(self) -> JsResult<Self, ai_agent_sdk_core::js_glue::Pending<Value>> {
        let table = self
            .table()
            .ok_or_else(|| self.error("Error", "Missing JS intrinsics"))?;
        let mut handle = std::ptr::null_mut();
        let promise = self.raw_output(|out| unsafe { sys::napi_create_promise(self.0, &mut handle, out) })?;
        let pending = Deferred {
            handle: Some(handle),
            table: Rc::downgrade(&table),
        };
        let promise = self.local(promise, Some(Type::Object))?;
        let finish = move |failed, value: Value| {
            let Ok(raw) = self.raw(&value) else { return };
            let Some(handle) = pending.claim() else { return };
            let settle = if failed {
                sys::napi_reject_deferred
            } else {
                sys::napi_resolve_deferred
            };
            let _ = self.check(unsafe { settle(self.0, handle, raw) });
        };
        Ok((promise, Box::new(finish)))
    }

    pub(super) fn drain_abandoned(self) {
        let Some(table) = self.table() else { return };
        if table.abandoned.borrow().is_empty() {
            return;
        }
        let handles = table.abandoned.take();
        let pending = self
            .global_value("Promise")
            .and_then(|ctor| self.call(&ctor, "race", &[self.array(&[])?]))
            .and_then(|promise| self.raw(&promise));
        if let Ok(pending) = pending {
            for handle in handles {
                let _ = self.check(unsafe { sys::napi_resolve_deferred(self.0, handle, pending) });
            }
        } else {
            table.abandoned.borrow_mut().extend(handles);
        }
    }
}
