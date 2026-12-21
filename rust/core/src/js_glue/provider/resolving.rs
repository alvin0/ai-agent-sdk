use super::{Js, JsResult, fuse, promise, task_options};
use std::{cell::RefCell, rc::Rc};

struct Resolving<J: Js> {
    js: J,
    connection: J::Value,
    active: RefCell<J::Value>,
    forwarding: RefCell<Option<(J::Value, J::Value)>>,
}

pub(super) fn resolving<J: Js>(js: J, [caller, display_name, prepare]: [J::Value; 3], hooks: J::Value) -> JsResult<J> {
    let connection = js.new_instance("AbortController", &[])?;
    let callbacks = js.new_instance("Map", &[])?;
    let state = Rc::new(Resolving {
        js,
        connection,
        active: RefCell::new(js.undefined()),
        forwarding: RefCell::new(None),
    });
    state.install_setup(&callbacks, prepare)?;
    let headers_state = Rc::clone(&state);
    let headers = js.function(move |[response, _, _]| {
        let result = js.opt_call(&headers_state.host()?, "responseHeaders", &[response])?;
        if js.nullish(&result) { js.array(&[]) } else { Ok(result) }
    })?;
    let fetch_state = Rc::clone(&state);
    let fetch = js.function(move |[url, init, _]| {
        let host = fetch_state.host()?;
        if js.is_undefined(&host) {
            return Err(js.error("Error", "The provider HTTP connection is unavailable"));
        }
        js.call_static(&host, "fetch", &[url, init])
    })?;
    let close_state = Rc::clone(&state);
    let close = js.function(move |_| {
        let state = Rc::clone(&close_state);
        promise(js, |scope| async move {
            let forwarding = state.forwarding.take();
            if let Some((signal, forward)) = forwarding {
                js.unlisten(&signal, &forward)?;
            }
            let active = state.active.borrow().clone();
            scope.wait_result(js.opt_call(&active, "close", &[])).await?;
            Ok(js.undefined())
        })
    })?;
    let signal = fuse(js, &[caller, js.get_static(&state.connection, "signal")?])?;
    js.record_static(&[
        ("plan", js.record_static(&[("setup", js.boolean(true))])?),
        (
            "host",
            js.record_static(&[("callbacks", callbacks), ("responseHeaders", headers), ("fetch", fetch)])?,
        ),
        ("taskOptions", task_options(js, signal, &display_name, hooks)?),
        ("displayName", display_name),
        ("close", close),
    ])
}

impl<J: Js> Resolving<J> {
    fn install_setup(self: &Rc<Self>, callbacks: &J::Value, prepare: J::Value) -> JsResult<J, ()> {
        let js = self.js;
        let weak = Rc::downgrade(self);
        // Bind the callback table in JavaScript so a cycle is visible to its collector.
        let setup = js.function(move |[callbacks, _, signal]| {
            let state = weak
                .upgrade()
                .ok_or_else(|| js.error("Error", "The provider HTTP connection is unavailable"))?;
            let prepare = prepare.clone();
            promise(js, |scope| state.setup(scope, [callbacks, signal, prepare]))
        })?;
        let setup = js.call_static(&setup, "bind", &[js.undefined(), callbacks.clone()])?;
        js.call_static(callbacks, "set", &[js.string("setup"), setup])?;
        Ok(())
    }

    async fn setup(
        self: Rc<Self>,
        scope: super::super::promise::Scope<J>,
        [callbacks, signal, prepare]: [J::Value; 3],
    ) -> JsResult<J> {
        let js = self.js;
        let invoked = js.invoke(&prepare, &js.undefined(), &[callbacks]);
        let active = scope.wait_result(invoked).await?;
        self.active.replace(active.clone());
        if js.truthy(&js.get_static(&signal, "aborted")?) {
            scope.wait_result(js.call_static(&active, "close", &[])).await?;
            js.call_static(&signal, "throwIfAborted", &[])?;
        }
        self.forward(&active)?;
        js.get_static(&active, "plan")
    }

    fn host(&self) -> JsResult<J> {
        let active = self.active.borrow().clone();
        self.js.opt_get_static(&active, "host")
    }

    fn forward(self: &Rc<Self>, active: &J::Value) -> JsResult<J, ()> {
        let js = self.js;
        let signal = js.get(&js.get_static(active, "taskOptions")?, "signal")?;
        let weak = Rc::downgrade(self);
        let forward = js.function(move |_| {
            if let Some(state) = weak.upgrade() {
                let active = state.active.borrow().clone();
                let present = js.opt_get_static(&active, "taskOptions")?;
                let reason = js.opt_get(&js.opt_get_static(&present, "signal")?, "reason")?;
                js.call_static(&state.connection, "abort", &[reason])?;
            }
            Ok(js.undefined())
        })?;
        js.listen(&signal, &forward)?;
        self.forwarding.replace(Some((signal.clone(), forward.clone())));
        if js.truthy(&js.get_static(&signal, "aborted")?) {
            js.invoke(&forward, &js.undefined(), &[])?;
        }
        Ok(())
    }
}
