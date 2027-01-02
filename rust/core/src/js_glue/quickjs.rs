mod settlement;
mod timer;

use super::{
    Js, JsResult, Type,
    promise::{Deferred, Scope, promise},
};
use crate::code_mode;
use std::{cell::RefCell, rc::Rc};

pub(super) fn create<J: Js>(js: J, options: J::Value, effects: J::Value) -> JsResult<J> {
    let number = |field: &str| -> JsResult<J> {
        let value = js.get(&options, field)?;
        Ok(if js.numeric(&value).is_some_and(|n| !n.is_finite()) {
            js.boolean(false)
        } else {
            value
        })
    };
    let config = policy(
        js,
        "quickJsOptions",
        &[
            js.get(&options, "mode")?,
            number("workerHeapMb")?,
            number("maxReplyBytes")?,
        ],
    )?;
    let mode = js.get(&config, "mode")?;
    let sync = js.equal(&mode, &js.string("sync"));
    use crate::code_mode::quickjs::QuickJsMode;
    let guest = if sync { QuickJsMode::Sync } else { QuickJsMode::Async };
    let style = match guest.call_style() {
        code_mode::CallStyle::Async => "await",
        code_mode::CallStyle::Direct => "direct",
    };
    let state = Rc::new(Executor {
        js,
        options,
        effects,
        config,
        mode,
        sync,
    });
    let execute = js.function(move |[request, bridge, _]| {
        let state = Rc::clone(&state);
        promise(js, |scope| async move { state.execute(scope, request, bridge).await })
    })?;
    js.record(&[
        ("id", js.string(guest.id())),
        ("callStyle", js.string(style)),
        ("execute", execute),
    ])
}

fn policy<J: Js>(js: J, name: &str, args: &[J::Value]) -> JsResult<J> {
    let raw = js.text(&js.stringify(js.array(args)?)?).unwrap_or_default();
    let result = code_mode::call_json(name, &raw).map_err(|message| {
        let class = if message.starts_with("mode must") {
            "TypeError"
        } else {
            "RangeError"
        };
        js.error(class, &message)
    })?;
    js.parse(js.string(&result))
}

fn failure<J: Js>(js: J, code: &str, message: J::Value) -> JsResult<J> {
    js.record(&[
        ("logs", js.array(&[])?),
        ("error", js.record(&[("code", js.string(code)), ("message", message)])?),
    ])
}

struct Executor<J: Js> {
    js: J,
    options: J::Value,
    effects: J::Value,
    config: J::Value,
    mode: J::Value,
    sync: bool,
}

#[derive(Clone)]
struct Program<J: Js> {
    request: J::Value,
    bridge: J::Value,
    limits: J::Value,
    entry: J::Value,
    plan: J::Value,
}

struct Channels<J: Js> {
    wake: J::Value,
    dropped: J::Value,
}

impl<J: Js> Executor<J> {
    async fn execute(self: &Rc<Self>, scope: Scope<J>, request: J::Value, bridge: J::Value) -> JsResult<J> {
        let js = self.js;
        let entry = self.resolve_entry()?;
        if js.is_undefined(&entry) {
            return failure(
                js,
                "EXECUTOR_UNAVAILABLE",
                js.string("the code executor is not installed"),
            );
        }
        let limits = match policy(js, "limits", &[js.get(&request, "limits")?]) {
            Ok(value) => value,
            Err(error) => {
                let error = js.caught(error)?;
                return failure(js, "INVALID_EXECUTOR_CONFIG", js.get(&error, "message")?);
            }
        };
        let plan = policy(
            js,
            "quickJsPlan",
            &[js.get(&request, "code")?, limits.clone(), self.mode.clone()],
        )?;
        if js.nullish(&plan) {
            let error = crate::code_mode::quickjs::source_failure();
            return failure(js, &error.code, js.string(&error.message));
        }
        let program = Program {
            request,
            bridge,
            limits,
            entry,
            plan,
        };
        let state = Rc::clone(self);
        let result = Rc::new(RefCell::new(None));
        let handle = Rc::clone(&result);
        let execute = js.function(move |_| {
            let state = Rc::clone(&state);
            let result = Rc::clone(&handle);
            let program = program.clone();
            promise(js, |scope| async move {
                let value = state.run(scope, program).await?;
                result.replace(Some(value));
                Ok(js.null())
            })
        })?;
        scope.wait_result(js.call(&self.effects, "run", &[execute])).await?;
        Ok(result.take().unwrap_or_else(|| js.undefined()))
    }

    fn resolve_entry(&self) -> JsResult<J> {
        let js = self.js;
        let entry = js.get(&self.options, "quickjsEntry")?;
        let entry = if js.nullish(&entry) {
            match js.call(&self.effects, "resolveEntry", &[]) {
                Ok(entry) => entry,
                Err(error) => {
                    let _ = js.caught(error);
                    js.undefined()
                }
            }
        } else {
            entry
        };
        self.entry_url(entry)
    }

    fn entry_url(&self, entry: J::Value) -> JsResult<J> {
        let js = self.js;
        let entry = if js.nullish(&entry) { js.string("") } else { entry };
        let url: JsResult<J, (J::Value, J::Value)> = (|| {
            let is_file = js.call(&entry, "startsWith", &[js.string("file:")])?;
            let url = if js.truthy(&is_file) {
                js.new_instance("URL", std::slice::from_ref(&entry))?
            } else {
                js.call(&self.effects, "pathToFileURL", &[entry])?
            };
            let path = js.call(&self.effects, "fileURLToPath", std::slice::from_ref(&url))?;
            Ok((url, path))
        })();
        let (url, path) = match url {
            Ok(pair) => pair,
            Err(error) => {
                let _ = js.caught(error);
                return Ok(js.undefined());
            }
        };
        if js.truthy(&js.call(&self.effects, "existsSync", &[path])?) {
            js.get(&url, "href")
        } else {
            Ok(js.undefined())
        }
    }

    async fn run(&self, scope: Scope<J>, program: Program<J>) -> JsResult<J> {
        let js = self.js;
        let wake = if self.sync {
            shared_array(js, "Int32Array", 4.0)?
        } else {
            js.undefined()
        };
        let channels = Channels {
            wake,
            dropped: shared_array(js, "BigInt64Array", 16.0)?,
        };
        let worker = self.worker(&program, &channels)?;
        let exited = self.exited(&worker)?;
        self.observe("workerStarted");
        let active = settlement::Run::start(js, worker.clone(), program, channels);
        let result = match active {
            Ok((run, pending)) => {
                let result = scope.wait_result(Ok(pending)).await;
                drop(run);
                result
            }
            Err(error) => Err(error),
        };
        scope.wait_result(js.call(&worker, "terminate", &[])).await?;
        scope.wait_result(Ok(exited)).await?;
        result
    }

    fn worker(&self, program: &Program<J>, channels: &Channels<J>) -> JsResult<J> {
        let js = self.js;
        let limits = js.object()?;
        js.copy_except(&limits, &program.plan, &["code", "guestApi"])?;
        js.set(&limits, "maxReplyBytes", &js.get(&self.config, "maxReplyBytes")?)?;
        let data = js.record(&[
            ("code", js.get(&program.plan, "code")?),
            ("guestApi", js.get(&program.plan, "guestApi")?),
            ("wake", channels.wake.clone()),
            ("prelude", js.get(&program.request, "prelude")?),
            ("dropped", channels.dropped.clone()),
            ("quickjsEntry", program.entry.clone()),
            ("catalog", js.get(&program.request, "catalog")?),
            ("limits", limits),
        ])?;
        let options = js.record(&[
            ("workerData", data),
            ("env", js.object()?),
            ("stdout", js.boolean(true)),
            ("stderr", js.boolean(true)),
            (
                "resourceLimits",
                js.record(&[
                    ("maxOldGenerationSizeMb", js.get(&self.config, "workerHeapMb")?),
                    ("maxYoungGenerationSizeMb", js.number(16.0)),
                ])?,
            ),
        ])?;
        if self.input_type()? {
            js.define(&options, "execArgv", &js.array(&[])?)?;
        }
        let file = if self.sync {
            "./worker-sync.mjs"
        } else {
            "./worker-async.mjs"
        };
        let base = js.get(&self.effects, "base")?;
        let file = js.new_instance("URL", &[js.string(file), base])?;
        js.construct(&js.get(&self.effects, "Worker")?, &[file, options])
    }

    fn input_type(&self) -> JsResult<J, bool> {
        let js = self.js;
        let args = js.get(&self.effects, "execArgv")?;
        for arg in js.elements(&args)? {
            if js
                .text(&arg)
                .is_some_and(|arg| arg == "--input-type" || arg.starts_with("--input-type="))
            {
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn exited(&self, worker: &J::Value) -> JsResult<J> {
        let js = self.js;
        let Deferred { promise, resolve, .. } = Deferred::new(js)?;
        let options = self.options.clone();
        let callback = js.function(move |_| {
            observe(js, &options, "workerExited");
            js.invoke(&resolve, &js.undefined(), &[])
        })?;
        js.call(worker, "once", &[js.string("exit"), callback])?;
        Ok(promise)
    }

    fn observe(&self, kind: &'static str) {
        observe(self.js, &self.options, kind);
    }
}

fn observe<J: Js>(js: J, options: &J::Value, kind: &'static str) {
    let result = js
        .get(options, "observer")
        .and_then(|observer| js.opt_call(&observer, kind, &[]));
    if let Err(error) = result {
        let _ = js.caught(error);
    }
}

fn shared_array<J: Js>(js: J, kind: &'static str, size: f64) -> JsResult<J> {
    let buffer = js.new_instance("SharedArrayBuffer", &[js.number(size)])?;
    js.new_instance(kind, &[buffer])
}

fn string<J: Js>(js: J, value: J::Value) -> JsResult<J> {
    if js.type_of(&value) == Type::String {
        Ok(value)
    } else {
        js.global_call("String", &[value])
    }
}
