use super::{Executor, Js, JsResult, argument, callback_with, from_ref, policy, text};
use crate::js_glue::promise::{Deferred, promise};

impl<J: Js> Executor<J> {
    pub(super) fn execute(&self, context: J::Value, bus: J::Value) -> JsResult<J> {
        let js = self.js;
        let pending = self.begin_execution(context, bus);
        promise(js, |scope| async move {
            let pending = pending?;
            if !js.is_undefined(&pending) {
                scope.wait_result(Ok(pending)).await?;
            }
            Ok(js.undefined())
        })
    }

    fn begin_execution(&self, context: J::Value, bus: J::Value) -> JsResult<J> {
        let js = self.js;
        let operations = self.helper("executionOperations", &[self.option("logger")?])?;
        if !self.admit(&context, &bus, &operations)? {
            return Ok(js.undefined());
        }
        let controller = js.new_instance("AbortController", &[])?;
        let running = js.record(&[
            ("controller", controller.clone()),
            ("contextId", js.get(&context, "contextId")?),
            ("eventBus", bus.clone()),
            ("canceled", js.boolean(false)),
        ])?;
        let deadline = self.helper(
            "createA2AScope",
            &[self.limit("taskTimeoutMs")?, js.get(&controller, "signal")?],
        )?;
        js.call(&self.running, "set", &[js.get(&context, "taskId")?, running.clone()])?;
        let data = js.record(&[
            ("executor", self.state.clone()),
            ("operations", operations),
            ("context", context),
            ("bus", bus),
            ("running", running),
            ("deadline", deadline),
        ])?;
        run(js, self, &data)
    }

    fn admit(&self, context: &J::Value, bus: &J::Value, operations: &J::Value) -> JsResult<J, bool> {
        let js = self.js;
        let task = self.helper("initialTask", from_ref(context))?;
        if let Err(error) = self.publish(bus, "task", task) {
            let error = js.caught(error)?;
            self.execution_failed(operations, &error)?;
            return Err(js.throw(error));
        }
        let task_id = js.get(context, "taskId")?;
        let facts = js.record(&[
            ("disposed", self.state("disposed")?),
            ("duplicate", js.call(&self.running, "has", from_ref(&task_id))?),
            ("taskId", task_id),
            ("count", js.get(&self.running, "size")?),
            ("limit", self.limit("maxRunningTasks")?),
        ])?;
        let failure = policy(js, "taskAdmission", &[facts])?;
        if js.nullish(&failure) {
            return Ok(true);
        }
        js.call(operations, "fail", &[js.get(&failure, "code")?])?;
        let error = js.new_instance("Error", &[js.get(&failure, "message")?])?;
        self.publish_failure(context, bus, error)?;
        Ok(false)
    }

    fn execution_failed(&self, operations: &J::Value, error: &J::Value) -> JsResult<J> {
        let code = self.helper("a2aErrorCode", from_ref(error))?;
        self.js.call(operations, "fail", &[code])
    }

    fn publish_failure(&self, context: &J::Value, bus: &J::Value, error: J::Value) -> JsResult<J> {
        let js = self.js;
        let expose = js.equal(&self.option("exposeInternalErrors")?, &js.boolean(true));
        let message = match crate::a2a::server::public_failure(expose) {
            Some(fixed) => js.string(fixed),
            None => self.helper("errorMessage", &[error])?,
        };
        let ids = ids(js, context)?;
        let message = self.helper("agentMessage", &[context.clone(), message])?;
        let status = self.helper("status", &[js.string("failed"), message])?;
        self.publish_status(bus, ids, status)
    }

    fn report_error(&self, error: J::Value, context: J::Value) -> JsResult<J> {
        let js = self.js;
        if js.is_undefined(&self.option("onError")?) {
            return Ok(js.undefined());
        }
        let data = js.record(&[("executor", self.state.clone()), ("error", error), ("context", context)])?;
        let defer = callback_with(js, &data, |js, data, _| {
            let executor = Executor::new(js, js.get(&data, "executor")?)?;
            let callback = callback_with(js, &data, |js, data, _| {
                let executor = Executor::new(js, js.get(&data, "executor")?)?;
                js.opt_call(
                    &executor.options,
                    "onError",
                    &[js.get(&data, "error")?, js.get(&data, "context")?],
                )
            })?;
            executor.helper("runA2AEffect", &[js.string("observeError"), callback])
        })?;
        let ready = js.call(&js.global_value("Promise")?, "resolve", &[])?;
        let observer = js.call(&ready, "then", &[defer])?;
        self.helper("waitForSettlement", &[observer, self.limit("observerTimeoutMs")?])
    }

    fn assert_access(&self, context: &J::Value) -> JsResult<J, ()> {
        let js = self.js;
        let user = js.get(&js.get(context, "context")?, "user")?;
        let required = js.equal(&self.option("requireAuthenticated")?, &js.boolean(true));
        let verified = required && js.equal(&js.opt_get(&user, "isAuthenticated")?, &js.boolean(true));
        crate::a2a::server::authenticate(required, verified).map_err(|e| js.error("Error", &e.0))?;
        let input = self.helper("byteLength", &[js.get(context, "userMessage")?])?;
        let limit = self.limit("maxInputBytes")?;
        if crate::a2a::server::oversized(
            js.numeric(&input).unwrap_or_default(),
            js.numeric(&limit).unwrap_or_default(),
        ) {
            let message = text(
                js,
                &[js.string("A2A input exceeds the "), limit, js.string("-byte limit")],
            )?;
            return Err(js.throw(js.new_instance("Error", &[message])?));
        }
        Ok(())
    }
}

fn run<J: Js>(js: J, executor: &Executor<J>, data: &J::Value) -> JsResult<J> {
    let callbacks = js.new_instance("Map", &[])?;
    let failures = js.new_instance("Map", &[])?;
    for name in [
        "acquire",
        "publishWorking",
        "runSession",
        "succeed",
        "taskAborted",
        "abort",
        "taskCanceled",
        "release",
    ] {
        let callback = callback_with(js, data, move |js, data, _| Execution::new(js, data)?.effect(name))?;
        js.call(&callbacks, "set", &[js.string(name), callback])?;
    }
    for name in ["fail", "reportError", "publishFailure"] {
        let callback = callback_with(js, data, move |js, data, args| {
            Execution::new(js, data)?.failure(name, argument(js, args))
        })?;
        js.call(&failures, "set", &[js.string(name), callback])?;
    }
    let cleanup = callback_with(js, data, |js, data, _| Execution::new(js, data)?.cleanup())?;
    let pending = executor.helper("runA2AExecution", &[callbacks, failures])?;
    js.call(&pending, "finally", &[cleanup])
}

// Drain stream consumers' promise jobs before starting the model, ahead of the next I/O turn.
fn yield_to_consumer<J: Js>(js: J) -> JsResult<J> {
    let turn = Deferred::new(js)?;
    let process = js.global_value("process")?;
    if js.type_of(&js.opt_get_static(&process, "nextTick")?) == crate::js_glue::Type::Function {
        js.call_static(&process, "nextTick", &[turn.resolve])?;
    } else {
        js.timer(0.0, &turn.resolve)?;
    }
    Ok(turn.promise)
}

struct Execution<J: Js> {
    executor: Executor<J>,
    data: J::Value,
}

impl<J: Js> Execution<J> {
    fn new(js: J, data: J::Value) -> JsResult<J, Self> {
        let executor = Executor::new(js, js.get(&data, "executor")?)?;
        Ok(Self { executor, data })
    }

    fn get(&self, key: &str) -> JsResult<J> {
        self.executor.js.get(&self.data, key)
    }

    fn signal(&self) -> JsResult<J> {
        self.executor.js.get(&self.get("deadline")?, "signal")
    }

    fn effect(&self, name: &str) -> JsResult<J> {
        let js = self.executor.js;
        match name {
            "acquire" => self.acquire(),
            "publishWorking" => {
                let ids = ids(js, &self.get("context")?)?;
                let status = self.executor.helper("status", &[js.string("working")])?;
                self.executor.publish_status(&self.get("bus")?, ids, status)?;
                yield_to_consumer(js)
            }
            "runSession" => self.run_session(),
            "succeed" => js.call(&self.get("operations")?, "success", &[]),
            "abort" => js.call(&self.get("operations")?, "abort", &[]),
            "taskAborted" => js.get(&self.signal()?, "aborted"),
            "taskCanceled" => js.get(&self.get("running")?, "canceled"),
            _ => self.cleanup(),
        }
    }

    fn failure(&self, name: &str, error: J::Value) -> JsResult<J> {
        match name {
            "fail" => self.executor.execution_failed(&self.get("operations")?, &error),
            "reportError" => self.executor.report_error(error, self.get("context")?),
            _ => self
                .executor
                .publish_failure(&self.get("context")?, &self.get("bus")?, error),
        }
    }

    fn acquire(&self) -> JsResult<J> {
        let js = self.executor.js;
        let data = self.data.clone();
        promise(js, |scope| async move {
            let execution = Self::new(js, data)?;
            let context = execution.get("context")?;
            execution.executor.assert_access(&context)?;
            let signal = execution.signal()?;
            let acquired = execution.executor.acquire(&scope, &context, &signal).await?;
            js.set(&execution.data, "acquired", &acquired)?;
            let state = js.get(&acquired, "state")?;
            let previous = js.get(&state, "tail")?;
            let wait = Deferred::new(js)?;
            js.set(&execution.data, "release", &wait.resolve)?;
            js.set(&state, "tail", &wait.promise)?;
            scope
                .wait_result(execution.executor.abortable(previous, &signal))
                .await?;
            js.call(&signal, "throwIfAborted", &[])
        })
    }

    fn run_session(&self) -> JsResult<J> {
        let js = self.executor.js;
        js.call(&self.signal()?, "throwIfAborted", &[])?;
        let state = js.get(&self.get("acquired")?, "state")?;
        let input = js.record(&[
            ("context", self.get("context")?),
            ("eventBus", self.get("bus")?),
            ("session", js.get(&state, "session")?),
            ("taskSignal", self.signal()?),
        ])?;
        let options = js.record(&[
            ("maxOutputBytes", self.executor.limit("maxOutputBytes")?),
            ("agentName", js.get(&self.executor.option("agent")?, "name")?),
        ])?;
        self.executor.helper("runSession", &[input, options])
    }

    fn cleanup(&self) -> JsResult<J> {
        let js = self.executor.js;
        if js.truthy(&self.get("released")?) {
            return Ok(js.undefined());
        }
        js.set(&self.data, "released", &js.boolean(true))?;
        js.call(&self.get("deadline")?, "dispose", &[])?;
        let release = self.get("release")?;
        if !js.is_undefined(&release) {
            js.invoke(&release, &js.undefined(), &[])?;
        }
        let acquired = self.get("acquired")?;
        if !js.is_undefined(&acquired) {
            self.executor.release(&acquired)?;
        }
        let task_id = js.get(&self.get("context")?, "taskId")?;
        let current = js.call(&self.executor.running, "get", from_ref(&task_id))?;
        if js.equal(&current, &self.get("running")?) {
            js.call(&self.executor.running, "delete", &[task_id])?;
        }
        Ok(js.undefined())
    }
}

fn ids<J: Js>(js: J, context: &J::Value) -> JsResult<J, [J::Value; 2]> {
    Ok([js.get(context, "taskId")?, js.get(context, "contextId")?])
}
