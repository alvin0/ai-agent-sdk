use super::{Js, JsResult};

/// Own callbacks passed to internal host tasks until the task settles.
pub(super) struct CallbackScope<J: Js> {
    js: J,
    owners: Vec<J::Callback>,
}

impl<J: Js> CallbackScope<J> {
    pub(super) fn new(js: J) -> Self {
        Self { js, owners: Vec::new() }
    }

    pub(super) fn function(&mut self, callback: impl Fn([J::Value; 3]) -> JsResult<J> + 'static) -> JsResult<J> {
        let (function, owner) = self.js.scoped_function(callback)?;
        self.owners.push(owner);
        Ok(function)
    }
}

pub(super) fn bind_callback<J: Js>(
    js: J,
    data: &J::Value,
    callback: impl Fn([J::Value; 3]) -> JsResult<J> + 'static,
) -> JsResult<J> {
    let function = js.function(callback)?;
    js.call(&function, "bind", &[js.undefined(), data.clone()])
}

// Never select an inherited function as a trampoline. The private owner
// packet can contain credentials and must only reach our own entry.
pub(super) fn slot<J: Js>(js: J, table: &J::Value, name: &'static str) -> JsResult<J> {
    if js.owns_slot(table, name)? {
        return js.get_object_static(table, name);
    }
    let object = js.global_value("Object")?;
    let key = js.string(name);
    let descriptor = js.record_static(&[("value", js.undefined()), ("writable", js.boolean(true))])?;
    js.call_static(&object, "defineProperty", &[table.clone(), key, descriptor])?;
    Ok(js.undefined())
}

/// The binding owns the stateless trampoline. It can never retain a user
/// object. Only a fresh bound function references the per-instance owner.
pub(super) fn bind_shared<J: Js>(
    js: J,
    name: &'static str,
    owner: &J::Value,
    callback: fn(J, [J::Value; 3]) -> JsResult<J>,
) -> JsResult<J> {
    let method = js.entry(name, callback)?;
    js.call_static(&method, "bind", &[js.undefined(), owner.clone()])
}

pub(super) fn callback_with<J: Js>(
    js: J,
    data: &J::Value,
    callback: impl Fn(J, J::Value, &[J::Value]) -> JsResult<J> + 'static,
) -> JsResult<J> {
    js.variadic(data, callback)
}

/// Run a void effect while retaining the receiver, arguments, and thrown value
/// on the JavaScript side of the bridge.
pub(super) async fn call_void<J: Js>(
    js: J,
    scope: &super::promise::Scope<J>,
    name: &str,
    invoke: impl FnOnce() -> JsResult<J>,
) -> JsResult<J, ()> {
    call_value(js, scope, name, invoke).await.map(|_| ())
}

/// Await a JavaScript effect without constructing another Rust task.
pub(super) async fn call_value<J: Js>(
    _js: J,
    scope: &super::promise::Scope<J>,
    _name: &str,
    invoke: impl FnOnce() -> JsResult<J>,
) -> JsResult<J> {
    scope.wait_result(Ok(invoke()?)).await
}

/// Borrow an opaque JavaScript value for a synchronous host effect.
pub(super) fn call_sync<J: Js>(_js: J, _name: &str, invoke: impl FnOnce() -> JsResult<J>) -> JsResult<J> {
    invoke()
}

/// Bind the complete private handle in one host effect. The closure owns no
/// JS references. The GC can trace the owner, hook table and all bound methods.
pub(super) fn bind_methods<J: Js>(
    js: J,
    (api, state): (&J::Value, &J::Value),
    names: &'static [&'static str],
    invoke: impl Fn(J::Value, J::Value, &'static str, [J::Value; 2]) -> JsResult<J> + 'static,
) -> JsResult<J> {
    let method = js.function5(move |[api, state, index, first, second]| {
        let slot = super::executor_codec::effect_id(js, &index)?;
        let name = usize::try_from(slot)
            .ok()
            .and_then(|i| names.get(i))
            .ok_or_else(|| js.error("TypeError", "Invalid handle method"))?;
        invoke(api, state, name, [first, second])
    })?;
    js.call(
        api,
        "bindHandleMethods",
        &[state.clone(), method, js.string(&names.join(","))],
    )
}

/// Resolve the reference before evaluating the argument list, as for obj.m(args).
pub(super) fn member<J: Js>(
    js: J,
    target: &J::Value,
    key: &'static str,
) -> JsResult<J, impl FnOnce(&[J::Value]) -> JsResult<J>> {
    let function = js.get_static(target, key)?;
    Ok(move |args: &[J::Value]| {
        js.invoke(&function, target, args)
            .or_else(|error| js.member_failure(&function, key, error))
    })
}

/// Bound trampolines otherwise expose carrier-dependent names and arity.
pub(super) fn signature<J: Js>(js: J, function: &J::Value, name: &str, arity: u8) -> JsResult<J, ()> {
    let property = |value| js.record_static(&[("value", value), ("configurable", js.boolean(true))]);
    let descriptors = js.record_static(&[
        ("name", property(js.string(name))?),
        ("length", property(js.number(f64::from(arity)))?),
    ])?;
    js.call_static(
        &js.global_value("Object")?,
        "defineProperties",
        &[function.clone(), descriptors],
    )?;
    Ok(())
}
