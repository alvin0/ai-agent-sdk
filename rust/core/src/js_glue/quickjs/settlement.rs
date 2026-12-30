use super::{Channels, Deferred, Js, JsResult, Program, failure, string, timer::Timer};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

pub(super) struct Run<J: Js> {
    js: J,
    worker: J::Value,
    signal: J::Value,
    wake: J::Value,
    dropped: J::Value,
    bridge: J::Value,
    logs: RefCell<Vec<J::Value>>,
    settled: Cell<bool>,
    abort: RefCell<Option<J::Value>>,
    timer: RefCell<Option<Rc<Timer<J>>>>,
    resolve: J::Value,
}

impl<J: Js> Run<J> {
    pub(super) fn start(
        js: J,
        worker: J::Value,
        Program {
            request,
            bridge,
            limits,
            ..
        }: Program<J>,
        Channels { wake, dropped }: Channels<J>,
    ) -> JsResult<J, (Rc<Self>, J::Value)> {
        let Deferred { promise, resolve, .. } = Deferred::new(js)?;
        let signal = js.get(&request, "signal")?;
        let run = Rc::new(Self {
            js,
            worker,
            signal,
            wake,
            dropped,
            bridge,
            logs: RefCell::default(),
            settled: Cell::default(),
            abort: RefCell::default(),
            timer: RefCell::default(),
            resolve,
        });
        if let Err(error) = run.listen(&request, &limits) {
            run.stop()?;
            return Err(error);
        }
        Ok((run, promise))
    }

    fn abort_program(&self) -> JsResult<J, ()> {
        let error = crate::code_mode::CodeModeError::aborted();
        self.fail(&error.code, &error.message)
    }

    fn listen(self: &Rc<Self>, request: &J::Value, limits: &J::Value) -> JsResult<J, ()> {
        let js = self.js;
        let delay = js.numeric(&js.get(limits, "wallMs")?).unwrap_or_default();
        let weak = Rc::downgrade(self);
        let expire = js.function(move |_| {
            if let Some(run) = weak.upgrade() {
                let deadline = crate::code_mode::quickjs::deadline(&delay.to_string());
                run.fail(&deadline.code, &deadline.message)?;
            }
            Ok(js.undefined())
        })?;
        self.timer.replace(Some(Timer::start(js, request, delay, expire)?));
        if js.truthy(&js.get(&self.signal, "aborted")?) {
            return self.abort_program();
        }
        let weak = Rc::downgrade(self);
        let abort = js.function(move |_| {
            if let Some(run) = weak.upgrade() {
                run.abort_program()?;
            }
            Ok(js.undefined())
        })?;
        js.listen(&self.signal, &abort)?;
        self.abort.replace(Some(abort));
        self.listen_worker("on", "message", Self::message)?;
        self.listen_worker("once", "error", Self::error)?;
        self.listen_worker("once", "exit", Self::exit)
    }

    fn listen_worker(
        self: &Rc<Self>,
        method: &str,
        event: &str,
        handle: fn(&Rc<Self>, J::Value) -> JsResult<J, ()>,
    ) -> JsResult<J, ()> {
        let js = self.js;
        let weak = Rc::downgrade(self);
        let callback = js.function(move |[event, ..]| {
            if let Some(run) = weak.upgrade() {
                handle(&run, event)?;
            }
            Ok(js.undefined())
        })?;
        js.call(&self.worker, method, &[js.string(event), callback])?;
        Ok(())
    }

    fn stop(&self) -> JsResult<J, ()> {
        if let Some(timer) = self.timer.take() {
            timer.stop()?;
        }
        if let Some(abort) = self.abort.take() {
            self.js.unlisten(&self.signal, &abort)?;
        }
        Ok(())
    }

    fn finish(&self, result: J::Value) -> JsResult<J, ()> {
        if self.settled.replace(true) {
            return Ok(());
        }
        self.stop()?;
        let js = self.js;
        let log = js.array(&self.logs.take())?;
        let atomics = js.global_value("Atomics")?;
        let count = |index| {
            let value = js.call(&atomics, "load", &[self.dropped.clone(), js.number(index)])?;
            js.global_call("Number", &[value])
        };
        let entries = count(0.0)?;
        let bytes = count(1.0)?;
        js.set(&result, "logs", &log)?;
        if js.truthy(&entries) {
            js.set(
                &result,
                "logsDropped",
                &js.record(&[("entries", entries), ("bytes", bytes)])?,
            )?;
        }
        js.invoke(&self.resolve, &js.undefined(), &[result])?;
        Ok(())
    }

    fn fail(&self, code: &str, message: &str) -> JsResult<J, ()> {
        self.fail_value(code, self.js.string(message))
    }

    fn fail_value(&self, code: &str, message: J::Value) -> JsResult<J, ()> {
        self.finish(failure(self.js, code, message)?)
    }

    fn error(self: &Rc<Self>, error: J::Value) -> JsResult<J, ()> {
        let js = self.js;
        let message = if js.is_instance(&error, &js.global_value("Error")?)? {
            let message = js.get(&error, "message")?;
            js.call(&message, "slice", &[js.number(0.0), js.number(256.0)])?
        } else {
            js.string("executor failed")
        };
        self.fail_value("EXECUTOR_FAILED", message)
    }

    fn exit(self: &Rc<Self>, exit: J::Value) -> JsResult<J, ()> {
        let code = self.js.text(&string(self.js, exit)?).unwrap_or_default();
        self.fail("EXECUTOR_EXITED", &format!("the executor exited with code {code}"))
    }

    fn message(self: &Rc<Self>, message: J::Value) -> JsResult<J, ()> {
        if self.settled.get() {
            return Ok(());
        }
        if let Err(error) = self.handle(&message) {
            let _ = self.js.caught(error);
            self.fail("EXECUTOR_FAILED", "the host could not process the program request")?;
        }
        Ok(())
    }

    fn handle(self: &Rc<Self>, message: &J::Value) -> JsResult<J, ()> {
        let js = self.js;
        let kind = js.get(message, "type")?;
        match js.text(&kind).as_deref() {
            Some("log") => self.logs.borrow_mut().push(string(js, js.get(message, "value")?)?),
            Some("result") => {
                self.finish(js.record(&[("logs", js.array(&[])?), ("result", js.get(message, "value")?)])?)?
            }
            Some("error") => self.guest_error(message)?,
            Some("load") => {
                let id = js.get(message, "id")?;
                if !js.is_undefined(&id) {
                    let handle = string(js, js.get(message, "handle")?)?;
                    let loaded = js.call(&self.bridge, "load", &[handle])?;
                    self.reply(id, &loaded, true)?;
                }
            }
            Some("call") => self.call(message)?,
            _ => (),
        }
        Ok(())
    }

    fn guest_error(&self, message: &J::Value) -> JsResult<J, ()> {
        use crate::code_mode::quickjs::GuestStage;
        let js = self.js;
        let stage = match js.text(&js.get(message, "stage")?).as_deref() {
            Some("setup") => GuestStage::Setup,
            Some("projection") => GuestStage::Projection,
            _ => GuestStage::Program,
        };
        if js.truthy(&js.get(message, "pending")?) {
            let error = stage.pending();
            return self.fail(&error.code, &error.message);
        }
        let reported = js.text(&js.get(message, "reported")?).unwrap_or_default();
        self.fail_value(stage.code(&reported), string(js, js.get(message, "message")?)?)
    }

    fn call(self: &Rc<Self>, message: &J::Value) -> JsResult<J, ()> {
        let js = self.js;
        let id = js.get(message, "id")?;
        if js.is_undefined(&id) {
            return Ok(());
        }
        let tool = string(js, js.get(message, "tool")?)?;
        let args = js.get(message, "args")?;
        let args = if js.is_undefined(&args) { js.object()? } else { args };
        let retain = js.equal(&js.get(message, "retain")?, &js.boolean(true));
        let response = js.call(
            &self.bridge,
            "call",
            &[tool, args, js.record(&[("retain", js.boolean(retain))])?],
        )?;
        let run = Rc::downgrade(self);
        let reply_id = id.clone();
        let success = js.function(move |[result, ..]| {
            if let Some(run) = run.upgrade().filter(|run| !run.settled.get()) {
                run.reply(reply_id.clone(), &result, false)?;
            }
            Ok(js.undefined())
        })?;
        let run = Rc::downgrade(self);
        let rejected = js.function(move |_| {
            if let Some(run) = run.upgrade().filter(|run| !run.settled.get()) {
                run.post_failure(
                    id.clone(),
                    js.string("PROGRAM_CLOSED"),
                    js.string("the host refused the call"),
                )?;
            }
            Ok(js.undefined())
        })?;
        js.call(&response, "then", &[success, rejected])?;
        Ok(())
    }

    fn reply(&self, id: J::Value, response: &J::Value, loaded: bool) -> JsResult<J, ()> {
        let js = self.js;
        if !js.truthy(&js.get(response, "ok")?) {
            return self.post_failure(id, js.get(response, "code")?, js.get(response, "message")?);
        }
        let body = js.record(&[
            ("value", js.get(response, "value")?),
            ("schema", js.get(response, "schema")?),
        ])?;
        if loaded {
            js.define(&body, "provenance", &js.get(response, "provenance")?)?;
        } else {
            copy_retention(js, response, &body)?;
        }
        let message = js.record(&[("id", id.clone()), ("ok", js.boolean(true)), ("body", body)])?;
        self.post(id, message)
    }

    fn post_failure(&self, id: J::Value, code: J::Value, message: J::Value) -> JsResult<J, ()> {
        let js = self.js;
        let reply = js.record(&[
            ("id", id.clone()),
            ("ok", js.boolean(false)),
            ("code", code),
            ("message", message),
        ])?;
        self.post(id, reply)
    }

    fn post(&self, id: J::Value, message: J::Value) -> JsResult<J, ()> {
        let js = self.js;
        if let Err(error) = js.call(&self.worker, "postMessage", &[message]) {
            let _ = js.caught(error);
            let refusal = js.record(&[
                ("id", id),
                ("ok", js.boolean(false)),
                ("code", js.string("TOOL_RESULT_UNCLONEABLE")),
                ("message", js.string("the host reply could not be cloned")),
            ])?;
            js.call(&self.worker, "postMessage", &[refusal])?;
        }
        if !js.is_undefined(&self.wake) {
            let atomics = js.global_value("Atomics")?;
            js.call(&atomics, "add", &[self.wake.clone(), js.number(0.0), js.number(1.0)])?;
            js.call(&atomics, "notify", &[self.wake.clone(), js.number(0.0)])?;
        }
        Ok(())
    }
}

fn copy_retention<J: Js>(js: J, response: &J::Value, body: &J::Value) -> JsResult<J, ()> {
    for field in ["handle", "retainRefused"] {
        let value = js.get(response, field)?;
        if !js.is_undefined(&value) {
            js.set(body, field, &value)?;
        }
    }
    Ok(())
}
