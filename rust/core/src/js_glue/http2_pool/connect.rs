use super::{Deferred, Js, JsResult, Pool};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

struct Connection<J: Js> {
    js: J,
    socket: J::Value,
    origin: J::Value,
    unsupported: J::Value,
    handlers: RefCell<Vec<(&'static str, J::Value)>>,
    timer: RefCell<Option<J::Value>>,
    connected: Cell<bool>,
    usable_settings: Cell<bool>,
    resolve: J::Value,
    reject: J::Value,
}

impl<J: Js> Pool<J> {
    pub(super) fn when_connected(&self, origin: &J::Value, socket: &J::Value) -> JsResult<J> {
        let js = self.js;
        let Deferred {
            promise,
            resolve,
            reject,
        } = Deferred::new(js)?;
        let state = Rc::new(Connection {
            js,
            socket: socket.clone(),
            origin: origin.clone(),
            unsupported: js.get(&self.hooks, "Http2UnsupportedError")?,
            handlers: RefCell::default(),
            timer: RefCell::default(),
            connected: Cell::default(),
            usable_settings: Cell::default(),
            resolve,
            reject,
        });
        let timeout = Rc::clone(&state);
        let timer = js.function(move |_| {
            let error = timeout.error("HTTP/2 connect to ", " timed out")?;
            js.call(&timeout.socket, "destroy", &[error])?;
            Ok(js.undefined())
        })?;
        state.timer.replace(Some(
            js.global_call("setTimeout", &[timer, js.get(&self.options, "connectTimeoutMs")?])?,
        ));
        state.install()?;
        Ok(promise)
    }
}

impl<J: Js> Connection<J> {
    fn install(self: &Rc<Self>) -> JsResult<J, ()> {
        let js = self.js;
        for (event, method) in [
            ("error", "once"),
            ("close", "once"),
            ("connect", "once"),
            ("remoteSettings", "on"),
        ] {
            let state = Rc::clone(self);
            let callback = js.function(move |args| state.event(event, args))?;
            self.handlers.borrow_mut().push((event, callback.clone()));
            js.call(&self.socket, method, &[js.string(event), callback])?;
        }
        Ok(())
    }

    fn event(&self, event: &str, [first, second, _]: [J::Value; 3]) -> JsResult<J> {
        let js = self.js;
        match event {
            "error" => self.fail(first),
            "close" => self.fail(self.error("HTTP/2 session to ", " closed before connecting")?),
            "connect" => self.connected(&second),
            _ => {
                let settings = js.get(&self.socket, "remoteSettings")?;
                let limit = js.get(&settings, "maxConcurrentStreams")?;
                let limit = if js.nullish(&limit) {
                    1.0
                } else {
                    let number = js.global_call("Number", &[limit])?;
                    js.numeric(&number).unwrap_or(f64::NAN)
                };
                self.usable_settings.set(limit > 0.0);
                self.ready()
            }
        }
    }

    fn connected(&self, socket: &J::Value) -> JsResult<J> {
        let js = self.js;
        if !js.equal(&js.get(socket, "alpnProtocol")?, &js.string("h2")) {
            self.fail(js.construct(&self.unsupported, std::slice::from_ref(&self.origin))?)?;
            js.call(&self.socket, "destroy", &[])?;
            return Ok(js.undefined());
        }
        self.connected.set(true);
        self.ready()
    }

    fn ready(&self) -> JsResult<J> {
        let js = self.js;
        if self.connected.get() && self.usable_settings.get() {
            self.cleanup()?;
            js.invoke(&self.resolve, &js.undefined(), &[])?;
        }
        Ok(js.undefined())
    }

    fn fail(&self, error: J::Value) -> JsResult<J> {
        let js = self.js;
        self.cleanup()?;
        let code = js.opt_get(&error, "code")?;
        let error = if js.equal(&code, &js.string("ERR_SSL_TLSV1_ALERT_NO_APPLICATION_PROTOCOL")) {
            js.construct(
                &self.unsupported,
                &[self.origin.clone(), js.record(&[("cause", error)])?],
            )?
        } else {
            error
        };
        js.invoke(&self.reject, &js.undefined(), &[error])
    }

    fn cleanup(&self) -> JsResult<J, ()> {
        let js = self.js;
        if let Some(timer) = self.timer.take() {
            js.clear_timer(timer)?;
        }
        for (event, callback) in self.handlers.take() {
            js.call(&self.socket, "off", &[js.string(event), callback])?;
        }
        Ok(())
    }

    fn error(&self, prefix: &str, suffix: &str) -> JsResult<J> {
        let js = self.js;
        let message = js.call(&js.string(prefix), "concat", &[self.origin.clone(), js.string(suffix)])?;
        js.new_instance("Error", &[message])
    }
}
