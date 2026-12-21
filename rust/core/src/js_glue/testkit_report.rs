use super::{
    Js, JsResult, Type,
    callback::{bind_callback, call_value},
    promise::{promise, race_abort},
};
use std::{cell::RefCell, rc::Rc, slice::from_ref};

pub(super) fn dispatch<J: Js>(js: J, args: J::Value, hooks: J::Value) -> JsResult<J> {
    let method = js.text(&js.get(&args, "0")?).unwrap_or_default();
    let args = js.get(&args, "1")?;
    let first = js.get(&args, "0")?;
    let second = js.get(&args, "1")?;
    let report = Report { js, hooks };
    match method.as_str() {
        "message" => report.message(&first),
        "collector" => report.collector(),
        "assemble" => report.assemble(first),
        "timeouts" => report.timeouts(&first),
        "within" => report.within(first, second),
        "assert" => report.assert_policy(
            "assert",
            js.record(&[("condition", js.boolean(js.truthy(&first))), ("message", second)])?,
        ),
        "required" if js.is_undefined(&first) => Err(js.error("Error", "dependent conformance case failed")),
        "required" => Ok(first),
        "fixture" => report.fixture(first),
        "assertPolicy" => report.assert_policy(&js.text(&first).unwrap_or_default(), second),
        "evidence" => report.evidence(&first),
        "checkResult" => report.result(first, &second),
        _ => Err(js.error("TypeError", "Unknown testkit report operation")),
    }
}

struct Report<J: Js> {
    js: J,
    hooks: J::Value,
}

impl<J: Js> Report<J> {
    fn message(&self, report: &J::Value) -> JsResult<J> {
        let js = self.js;
        let (failed, _failed) = js.scoped_function(move |[check, _, _]| {
            Ok(js.boolean(js.equal(&js.get(&check, "status")?, &js.string("failed"))))
        })?;
        let (message, _message) = js.scoped_function(move |[check, _, _]| js.get(&check, "message"))?;
        let checks = js.call(&js.get(report, "checks")?, "filter", &[failed])?;
        let messages = js.call(&checks, "map", &[message])?;
        let message = js.call(&messages, "join", &[js.string("; ")])?;
        js.call(&js.string("Provider conformance failed: "), "concat", &[message])
    }

    fn collector(&self) -> JsResult<J> {
        let js = self.js;
        let checks = js.array(&[])?;
        let data = js.record(&[("checks", checks.clone()), ("hooks", self.hooks.clone())])?;
        let record = bind_callback(js, &data, move |[data, id, error]| {
            let report = Self {
                js,
                hooks: js.get(&data, "hooks")?,
            };
            report.record(&js.get(&data, "checks")?, id, &error)
        })?;
        let check = bind_callback(js, &data, move |[data, id, task]| {
            let report = Self {
                js,
                hooks: js.get(&data, "hooks")?,
            };
            let checks = js.get(&data, "checks")?;
            promise(js, |scope| async move {
                let outcome = call_value(js, &scope, "testkit.check", || js.invoke(&task, &js.undefined(), &[])).await;
                let failure = check_failure(js, outcome)?;
                report.record(&checks, id, &failure)
            })
        })?;
        js.record(&[("checks", checks), ("record", record), ("check", check)])
    }

    fn record(&self, checks: &J::Value, id: J::Value, error: &J::Value) -> JsResult<J> {
        let entry = self.freeze(self.result(id, error)?)?;
        self.js.call(checks, "push", &[entry])?;
        Ok(self.js.undefined())
    }

    fn result(&self, id: J::Value, error: &J::Value) -> JsResult<J> {
        let js = self.js;
        let facts = self.evidence(error)?;
        js.set(&facts, "id", &id)?;
        self.policy("check", &[facts])
    }

    fn evidence(&self, error: &J::Value) -> JsResult<J> {
        let js = self.js;
        let safe = js.is_instance(error, &js.get(&self.hooks, "ConformanceAssertionError")?)?
            || js.is_instance(error, &js.get(&self.hooks, "ConformanceTimeoutError")?)?;
        js.record(&[
            ("failed", js.boolean(!js.is_undefined(error))),
            (
                "detail",
                if safe {
                    js.get(error, "message")?
                } else {
                    js.undefined()
                },
            ),
        ])
    }

    fn assemble(&self, checks: J::Value) -> JsResult<J> {
        let js = self.js;
        let (status, _owner) = js.scoped_function(move |[check, _, _]| js.get(&check, "status"))?;
        let statuses = js.call(&checks, "map", &[status])?;
        let totals = self.policy("report", &[statuses])?;
        let checks = self.freeze(js.call(&js.global_value("Array")?, "from", &[checks])?)?;
        self.freeze(js.record(&[
            ("schemaVersion", js.get(&totals, "schemaVersion")?),
            ("status", js.get(&totals, "status")?),
            ("checks", checks),
            ("passed", js.get(&totals, "passed")?),
            ("failed", js.get(&totals, "failed")?),
        ])?)
    }

    fn timeouts(&self, options: &J::Value) -> JsResult<J> {
        let js = self.js;
        let defaults = js.get(&self.hooks, "config")?;
        let timeouts = js.object()?;
        for field in ["caseTimeoutMs", "startupTimeoutMs", "closeTimeoutMs"] {
            let value = js.get(options, field)?;
            let value = if js.nullish(&value) {
                js.get(&defaults, field)?
            } else {
                value
            };
            let fact = if js.type_of(&value) == Type::Number {
                value
            } else {
                js.null()
            };
            js.set(&timeouts, field, &self.policy("timeout", &[fact])?)?;
        }
        self.freeze(timeouts)
    }

    fn within(&self, value: J::Value, timeout: J::Value) -> JsResult<J> {
        let js = self.js;
        let alarm = js.call(&js.global_value("AbortSignal")?, "timeout", &[timeout])?;
        let controller = js.new_instance("AbortController", &[])?;
        let signal = js.get(&controller, "signal")?;
        let data = js.record(&[
            ("controller", controller),
            ("class", js.get(&self.hooks, "ConformanceTimeoutError")?),
        ])?;
        let expire = bind_callback(js, &data, move |[data, _, _]| {
            let error = js.construct(&js.get(&data, "class")?, &[])?;
            js.call(&js.get(&data, "controller")?, "abort", &[error])
        })?;
        promise(js, |scope| async move {
            js.listen(&alarm, &expire)?;
            let outcome = scope
                .wait_result(race_abort(js, &value, signal, "conformance case timed out"))
                .await;
            js.unlisten(&alarm, &expire)?;
            outcome
        })
    }

    fn fixture(&self, callback: J::Value) -> JsResult<J> {
        let js = self.js;
        let result = Rc::new(RefCell::new(js.undefined()));
        let captured = Rc::clone(&result);
        let (effect, _owner) = js.scoped_function(move |_| {
            let value = js.invoke(&callback, &js.undefined(), &[])?;
            captured.replace(value);
            Ok(js.undefined())
        })?;
        self.policy("effect", &[js.null(), effect])?;
        Ok(result.replace(js.undefined()))
    }

    fn assert_policy(&self, name: &str, input: J::Value) -> JsResult<J> {
        let js = self.js;
        let constructor = js.get(&self.hooks, "ConformanceAssertionError")?;
        let (rehydrate, _owner) = js.scoped_function(move |[kind, message, _]| {
            if js.equal(&kind, &js.string("ConformanceAssertionError")) {
                js.construct(&constructor, from_ref(&message))
            } else {
                Ok(js.undefined())
            }
        })?;
        self.policy(name, &[input, js.undefined(), rehydrate])?;
        Ok(js.undefined())
    }

    fn policy(&self, name: &str, args: &[J::Value]) -> JsResult<J> {
        let js = self.js;
        let mut argv = vec![js.string(&format!("testkit.{name}"))];
        argv.extend_from_slice(args);
        js.invoke(&js.get(&self.hooks, "policy")?, &js.undefined(), &argv)
    }

    fn freeze(&self, value: J::Value) -> JsResult<J> {
        self.js.call(&self.js.global_value("Object")?, "freeze", &[value])
    }
}

pub(super) fn check_failure<J: Js, T>(js: J, outcome: JsResult<J, T>) -> JsResult<J> {
    let Err(error) = outcome else {
        return Ok(js.undefined());
    };
    let value = js.caught(error)?;
    if js.nullish(&value) {
        js.new_instance("Error", &[js.string("check failed without a value")])
    } else {
        Ok(value)
    }
}
