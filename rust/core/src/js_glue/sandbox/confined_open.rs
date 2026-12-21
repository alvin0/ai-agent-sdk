use super::{Js, JsResult, run_task, task_handle};
use crate::{
    io::bridge::{BridgeTask, SyncEffects, callback_error},
    js_glue::promise::promise,
    sandbox::node::confined_open::{Action, run},
};
use serde_json::Value;
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    slice::from_ref,
};

struct FileEffects<J: Js> {
    js: J,
    hooks: J::Value,
    fence: J::Value,
    path: J::Value,
    options: J::Value,
    resolver: J::Value,
    data: J::Value,
    parent: RefCell<J::Value>,
    handle: RefCell<J::Value>,
    no_follow: Cell<i32>,
}

pub(super) fn start<J: Js>(js: J, args: J::Value, hooks: J::Value, action: Action) -> JsResult<J> {
    enter(js, &args, hooks, action)
        .or_else(|error| js.call(&js.global_value("Promise")?, "reject", &[js.caught(error)?]))
}

fn enter<J: Js>(js: J, args: &J::Value, hooks: J::Value, action: Action) -> JsResult<J> {
    let host = effects(js, args, hooks, action)?;
    let call = {
        let host = Rc::clone(&host);
        js.function(move |[name, _, _]| host.clone().call(&js.text(&name).unwrap_or_default()))?
    };
    let decode = {
        let host = Rc::clone(&host);
        js.function(move |_| {
            Ok(match action {
                Action::Open => host.handle.borrow().clone(),
                Action::Write => js.undefined(),
            })
        })?
    };
    let rehydrate = js.function(move |[error, _, _]| {
        if !js.truthy(&js.get(&error, "confinedOpenDenied")?) {
            return Ok(error);
        }
        js.construct(
            &js.get(&host.hooks, "SandboxDeniedError")?,
            &[
                host.path.clone(),
                js.string("workspace-write"),
                js.get(&host.fence, "writableRoots")?,
            ],
        )
    })?;
    let sync = SyncEffects::from_dispatch(
        |_, _| Err("No synchronous confined open effect".into()),
        |_| Err("No randomness for confined open".into()),
    );
    let task = BridgeTask::new(sync, move |host, signal| async move {
        run(&host, &signal, action)
            .await
            .map(|()| Value::Null)
            .map_err(callback_error)
    });
    let host = js.record(&[("call", call)])?;
    let options = js.record(&[
        ("opaqueErrors", js.boolean(true)),
        ("decodeResult", decode),
        ("rehydrateUnhandledError", rehydrate),
    ])?;
    run_task(js, js.array(&[task_handle(js, task)?, host, options, js.undefined()])?)
}

fn effects<J: Js>(js: J, args: &J::Value, hooks: J::Value, action: Action) -> JsResult<J, Rc<FileEffects<J>>> {
    let (options, data) = match action {
        Action::Open => (js.get(args, "2")?, js.undefined()),
        Action::Write => (js.get(args, "3")?, js.get(args, "2")?),
    };
    let resolver = js.get(&options, "resolver")?;
    let resolver = if js.nullish(&resolver) {
        js.invoke(&js.get(&hooks, "nodePathResolver")?, &js.undefined(), &[])?
    } else {
        resolver
    };
    Ok(Rc::new(FileEffects {
        js,
        hooks,
        fence: js.get(args, "0")?,
        path: js.get(args, "1")?,
        options,
        resolver,
        data,
        parent: RefCell::new(js.undefined()),
        handle: RefCell::new(js.undefined()),
        no_follow: Cell::new(0),
    }))
}

impl<J: Js> FileEffects<J> {
    fn call(self: Rc<Self>, name: &str) -> JsResult<J> {
        let js = self.js;
        match name {
            "captureParent" | "sameParent" => self.parent(name == "captureParent"),
            "assertWritable" => self.no_result(self.js.call(&self.fence, "assertWritable", from_ref(&self.path))),
            "noFollow" => {
                let flag = self.flag("O_NOFOLLOW")?;
                self.no_follow.set(flag);
                Ok(js.boolean(flag != 0))
            }
            "linkPresent" => {
                let pending = js.opt_call(&self.resolver, "readLink", from_ref(&self.path));
                promise(js, |scope| async move {
                    Ok(js.boolean(!js.is_undefined(&scope.wait_result(pending).await?)))
                })
            }
            "open" => self.open(),
            "write" => {
                let handle = self.handle.borrow().clone();
                self.no_result(js.call(&handle, "write", from_ref(&self.data)))
            }
            "close" | "discard" => self.close(name == "discard"),
            _ => Err(js.error("Error", "Unknown confined file effect")),
        }
    }

    fn no_result(&self, pending: JsResult<J>) -> JsResult<J> {
        let js = self.js;
        promise(js, |scope| async move {
            scope.wait_result(pending).await?;
            Ok(js.null())
        })
    }

    fn parent(self: Rc<Self>, first: bool) -> JsResult<J> {
        let js = self.js;
        let dirname = js.invoke(&js.get(&self.hooks, "dirname")?, &js.undefined(), from_ref(&self.path))?;
        let pending = js.call(&self.resolver, "realpath", &[dirname]);
        promise(js, |scope| async move {
            let parent = scope.wait_result(pending).await?;
            if first {
                self.parent.replace(parent);
                Ok(js.null())
            } else {
                Ok(js.boolean(js.equal(&parent, &self.parent.borrow())))
            }
        })
    }

    fn flag(&self, name: &str) -> JsResult<J, i32> {
        let js = self.js;
        let value = js.get(&js.get(&self.hooks, "constants")?, name)?;
        Ok(js
            .numeric(&value)
            .and_then(|value| value.to_string().parse().ok())
            .unwrap_or_default())
    }

    fn open(self: Rc<Self>) -> JsResult<J> {
        let js = self.js;
        let mut flags = self.flag("O_WRONLY")? | self.flag("O_CREAT")? | self.no_follow.get();
        let append = js.equal(&js.get(&self.options, "truncate")?, &js.boolean(false));
        flags |= self.flag(if append { "O_APPEND" } else { "O_TRUNC" })?;
        let mode = js.get(&self.options, "mode")?;
        let pending = js.invoke(
            &js.get(&self.hooks, "open")?,
            &js.undefined(),
            &[self.path.clone(), js.number(f64::from(flags)), mode],
        );
        promise(
            js,
            |scope| async move { self.finish_open(scope.wait_result(pending).await) },
        )
    }

    fn finish_open(&self, result: JsResult<J>) -> JsResult<J> {
        let js = self.js;
        match result {
            Ok(handle) => {
                self.handle.replace(handle);
                Ok(js.boolean(true))
            }
            Err(error) => {
                let error = js.caught(error)?;
                let code = js.text(&js.get(&error, "code")?);
                if matches!(code.as_deref(), Some("ELOOP" | "EMLINK")) {
                    Ok(js.boolean(false))
                } else {
                    Err(js.throw(error))
                }
            }
        }
    }

    fn close(&self, discard: bool) -> JsResult<J> {
        let js = self.js;
        let handle = self.handle.borrow().clone();
        let pending = js.call(&handle, "close", &[])?;
        promise(js, |scope| async move {
            let result = scope.wait_result(Ok(pending)).await;
            if !discard {
                result?;
            }
            Ok(js.null())
        })
    }
}
