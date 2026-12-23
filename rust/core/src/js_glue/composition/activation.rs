mod cleanup;
mod registrations;

use super::{from_host, scalar, to_host};
use crate::js_glue::{
    Js, JsResult, Type,
    callback::callback_with,
    promise::Deferred,
    session::{freeze, property},
};
use serde_json::{Value, json};

pub(in crate::js_glue) fn dispatch<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let operation = js.text(&js.get(args, "0")?).unwrap_or_default();
    let args = js.get(args, "1")?;
    match operation.as_str() {
        "new" => create(js, &args),
        "asynchronous" => Ok(js.boolean(asynchronous(js, &js.get(&args, "0")?)?)),
        "closeRow" => close_row(js, js.get(&args, "0")?, js.get(&args, "1")?),
        "install" => install_providers(js, &args),
        "lifecycleError" | "claimError" => activation_error(js, &js.get(&args, "0")?, &operation),
        _ => Err(js.error("TypeError", "Unknown provider activation operation")),
    }
}

fn create<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let owner = js.get(args, "0")?;
    let input = js.get(args, "1")?;
    let hooks = js.get(args, "2")?;
    let phase = js.construct(&js.get(&hooks, "EmbeddingActivation")?, &[])?;
    let logger = js.get(&input, "logger")?;
    js.set(&owner, "logger", &logger)?;
    let index = js.get(&input, "index")?;
    let report_id = js.call(&js.string("provider-"), "concat", std::slice::from_ref(&index))?;
    let child = js.call(&logger, "child", &[js.record(&[("providerIndex", index)])?])?;
    let operation = js.invoke(
        &js.get(&hooks, "beginCoreCapabilityOperation")?,
        &js.undefined(),
        &[child, js.string("core-provider"), js.string("setup")],
    )?;
    let activation = Activation {
        js,
        state: js.record(&[
            ("owner", owner.clone()),
            ("input", input),
            ("hooks", hooks),
            ("phase", phase),
            ("id", report_id),
            ("operation", operation),
            ("registrations", js.array(&[])?),
            ("failureCode", js.string("CAPABILITY_STARTUP_FAILED")),
        ])?,
    };
    for name in ["install", "setup", "closeGeneration", "registerRoutes", "use"] {
        let method = activation.callback(move |activation, args| activation.method(name, args))?;
        property(js, &owner, name, ("value", method))?;
    }
    Ok(js.undefined())
}

fn install_providers<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let providers = js.get(args, "0")?;
    let options = js.get(args, "1")?;
    let start = js.get(args, "2")?;
    let check = js.get(args, "3")?;
    js.invoke(&check, &js.undefined(), &[js.get(&options, "signal")?])?;
    let installed = js.opt_get(&js.get(&options, "shared")?, "installed")?;
    let installed = if js.nullish(&installed) {
        js.array(&[])?
    } else {
        installed
    };
    let offset = js.numeric(&js.get(&installed, "length")?).unwrap_or_default();
    let length = from_host(js, js.get(&providers, "length")?)?;
    policy(js, "install", length, |_, index| {
        let index = to_host(js, &index)?;
        let position = js
            .text(&js.global_call("String", std::slice::from_ref(&index))?)
            .unwrap_or_default();
        let index = js.number(js.numeric(&index).unwrap_or_default() + offset);
        js.invoke(
            &start,
            &js.undefined(),
            &[js.get(&providers, &position)?, installed.clone(), index],
        )?;
        Ok(Value::Null)
    })?;
    freeze(js, js.call(&js.global_value("Array")?, "from", &[installed])?)
}

struct Activation<J: Js> {
    js: J,
    state: J::Value,
}

impl<J: Js> Activation<J> {
    fn get(&self, key: &str) -> JsResult<J> {
        self.js.get(&self.state, key)
    }
    fn set(&self, key: &str, value: J::Value) -> JsResult<J, ()> {
        self.js.set(&self.state, key, &value)
    }
    fn input(&self, key: &str) -> JsResult<J> {
        self.js.get(&self.get("input")?, key)
    }
    fn options(&self, key: &str) -> JsResult<J> {
        self.js.get(&self.input("options")?, key)
    }

    fn hook(&self, name: &str) -> JsResult<J> {
        self.js.get(&self.get("hooks")?, name)
    }

    fn callback(&self, f: impl Fn(Self, &[J::Value]) -> JsResult<J> + 'static) -> JsResult<J> {
        callback_with(self.js, &self.state, move |js, state, args| f(Self { js, state }, args))
    }

    fn phase(&self, method: &'static str) -> JsResult<J> {
        self.js.opt_call(&self.get("phase")?, method, &[])
    }

    fn check_abort(&self, signal: &J::Value) -> JsResult<J> {
        self.js.invoke(
            &self.hook("checkPreflightAbort")?,
            &self.js.undefined(),
            std::slice::from_ref(signal),
        )
    }

    fn aborted(&self, signal: &J::Value) -> JsResult<J, bool> {
        Ok(self
            .js
            .equal(&self.js.opt_get(signal, "aborted")?, &self.js.boolean(true)))
    }

    fn fail_operation(&self, error: &J::Value, aborted: bool) -> JsResult<J, Value> {
        let operation = self.get("operation")?;
        if aborted {
            self.js.call(&operation, "abort", &[])?;
        } else {
            self.js.call(&operation, "fail", std::slice::from_ref(error))?;
        }
        Ok(Value::Null)
    }

    fn embedding(&self) -> JsResult<J, bool> {
        Ok(self.js.truthy(&self.input("embedding")?))
    }
    fn allowed(&self) -> JsResult<J, Value> {
        from_host(self.js, self.js.get(&self.input("provider")?, "routes")?)
    }

    fn method(&self, name: &str, args: &[J::Value]) -> JsResult<J> {
        let js = self.js;
        let arg = |index| args.get(index).cloned().unwrap_or_else(|| js.undefined());
        match name {
            "install" => self.install(arg(0)),
            "setup" => self.setup(arg(0)),
            "registerRoutes" => self.register_routes(&arg(0), arg(1)),
            "use" => self.use_middleware(arg(0)),
            _ => {
                let status = js.get(&self.finish_cleanup()?, "status")?;
                if !js.equal(&status, &js.string("closed")) {
                    return Err(js.error("Error", "Provider cleanup did not complete"));
                }
                Ok(js.undefined())
            }
        }
    }

    fn setup(&self, invoke: J::Value) -> JsResult<J> {
        let js = self.js;
        let signal = self.options("signal")?;
        let embedding = self.embedding()?;
        let mut result = js.undefined();
        let input = json!({"routes": self.allowed()?, "embedding": embedding});
        let attempted = policy(js, "setup", input, |effect, _| {
            match effect {
                "invoke" => result = js.invoke(&invoke, &js.undefined(), &[])?,
                "seal" => {
                    self.phase("seal")?;
                }
                "result" => return self.setup_result(&result),
                "asyncError" => {
                    self.set("failureCode", js.string("PROVIDER_SETUP_ASYNC_UNSUPPORTED"))?;
                    return Err(js.error("Error", "Asynchronous provider setup is unsupported"));
                }
                "abort" => {
                    self.check_abort(&signal)?;
                }
                "activeRoutes" => return self.active_routes(None),
                "claimError" => return self.fail("claimError"),
                _ => {
                    js.call(&self.get("operation")?, "success", &[])?;
                }
            }
            Ok(Value::Null)
        });
        let settled = match attempted {
            Ok(_) => Ok(js.undefined()),
            Err(error) => self.setup_failure(error, &signal, embedding),
        };
        if js.truthy(&self.phase("canSetup")?) {
            self.phase("seal")?;
        }
        settled
    }

    fn setup_result(&self, result: &J::Value) -> JsResult<J, Value> {
        let js = self.js;
        let callable = js.type_of(result) == Type::Function;
        self.set("cleanup", if callable { result.clone() } else { js.undefined() })?;
        let status = if asynchronous(js, result)? {
            "async"
        } else if !js.is_undefined(result) && !callable {
            "invalid"
        } else {
            "ready"
        };
        Ok(json!(status))
    }

    fn setup_failure(&self, error: J::Error, signal: &J::Value, embedding: bool) -> JsResult<J> {
        let js = self.js;
        let error = js.caught(error)?;
        policy(js, "setupFailure", Value::Null, |effect, _| {
            match effect {
                "logFailure" => return self.fail_operation(&error, self.aborted(signal)?),
                "rememberAbort" => self.set("failureWasAbort", js.boolean(self.aborted(signal)?))?,
                "seal" => {
                    self.phase("seal")?;
                }
                "needsCleanup" => {
                    return Ok(json!(
                        !js.is_undefined(&self.get("cleanup")?) || embedding && self.has_active()?
                    ));
                }
                _ => {
                    self.finish_cleanup()?;
                }
            }
            Ok(Value::Null)
        })?;
        Err(js.throw(error))
    }

    fn fail<T>(&self, kind: &str) -> JsResult<J, T> {
        Err(self
            .js
            .throw(activation_error(self.js, &self.hook("AgentSdkError")?, kind)?))
    }
}

fn activation_error<J: Js>(js: J, class: &J::Value, kind: &str) -> JsResult<J> {
    let (message, code) = if kind == "claimError" {
        (
            "Provider registration must cover its declared routes exactly once",
            "PROVIDER_CLAIMS_INVALID",
        )
    } else {
        (
            "Provider registration is outside setup or cleanup",
            "PROVIDER_REGISTRAR_SEALED",
        )
    };
    js.construct(class, &[js.string(message), js.string(code)])
}

fn asynchronous<J: Js>(js: J, value: &J::Value) -> JsResult<J, bool> {
    if !matches!(js.type_of(value), Type::Object | Type::Function) {
        return Ok(false);
    }
    let then = match js.get(value, "then") {
        Ok(then) => then,
        Err(error) => {
            js.caught(error)?;
            return Ok(true);
        }
    };
    if js.type_of(&then) != Type::Function {
        return Ok(false);
    }
    let deferred = Deferred::new(js)?;
    if let Err(error) = js.invoke(&then, value, &[deferred.resolve, deferred.reject.clone()]) {
        js.invoke(&deferred.reject, &js.undefined(), &[js.caught(error)?])?;
    }
    let ignore = js.function(move |_| Ok(js.undefined()))?;
    js.call(&deferred.promise, "catch", &[ignore])?;
    Ok(true)
}

fn close_row<J: Js>(js: J, id: J::Value, code: J::Value) -> JsResult<J> {
    let row = policy(
        js,
        "closeRow",
        json!({"id": from_host(js, id)?, "code": from_host(js, code)?}),
        |_, _| Ok(Value::Null),
    )?;
    freeze_report(js, to_host(js, &row)?)
}

fn freeze_report<J: Js>(js: J, report: J::Value) -> JsResult<J> {
    let error = js.get(&report, "error")?;
    if !js.is_undefined(&error) {
        freeze(js, error)?;
    }
    freeze(js, report)
}

fn policy<J: Js>(
    js: J,
    action: &str,
    input: Value,
    effect: impl FnMut(&str, Value) -> JsResult<J, Value>,
) -> JsResult<J, Value> {
    super::policy(
        js,
        "providerActivation",
        &json!({"action": action, "input": input}),
        effect,
    )
}
