mod generation;
use crate::mcp::startup::{Candidate, Connection, establish};

use super::{Js, JsResult, invoke, text};
use crate::js_glue::{
    callback::bind_callback,
    promise::{Scope, promise},
};
use std::{cell::RefCell, slice::from_ref};

pub(super) fn open<J: Js>(js: J, input: &J::Value, hooks: J::Value) -> JsResult<J> {
    let host = js.get(input, "0")?;
    let reconnect = js.truthy(&js.get(input, "1")?);
    promise(js, |scope| async move {
        let attempt = if reconnect {
            js.get(&host, "reconnectAttempts")?
        } else {
            js.number(0.0)
        };
        let operation = invoke(
            js,
            &hooks,
            "beginIntegrationOperation",
            &[
                js.get(&js.get(&host, "options")?, "logger")?,
                js.get(&host, "integrationFamily")?,
                js.string(if reconnect { "reconnect" } else { "connect" }),
            ],
        )?;
        js.call(
            &host,
            "publish",
            &[
                js.string(if reconnect { "reconnecting" } else { "connecting" }),
                attempt,
            ],
        )?;
        let mut factories = Vec::new();
        for key in ["transportFactory", "fallbackTransportFactory"] {
            let factory = js.get(&host, key)?;
            if !js.is_undefined(&factory) {
                factories.push(factory);
            }
        }
        let candidates = factories.len() as u64;
        let state = Startup {
            js,
            host,
            hooks,
            operation,
            factories: js.array(&factories)?,
            failed: RefCell::default(),
        };
        establish(&Open(&state, &scope), candidates).await
    })
}

struct Startup<J: Js> {
    js: J,
    host: J::Value,
    hooks: J::Value,
    operation: J::Value,
    factories: J::Value,
    failed: RefCell<Option<Failure<J>>>,
}

#[derive(Clone)]
struct Failure<J: Js> {
    error: J::Value,
    failure: J::Value,
    generation: J::Value,
    transport: J::Value,
}

struct Open<'a, J: Js>(&'a Startup<J>, &'a Scope<J>);
impl<J: Js> Connection for Open<'_, J> {
    type Output = J::Value;
    type Error = J::Error;
    async fn attempt(&self, index: u64) -> JsResult<J, Candidate> {
        let index = u32::try_from(index).map_err(|_| self.0.js.error("RangeError", "Invalid candidate index"))?;
        self.0.connect(self.1, self.0.js.number(f64::from(index))).await
    }
    async fn authorize(&self) -> JsResult<J> {
        self.1.wait_result(self.0.authorize()).await
    }
    async fn close(&self) -> JsResult<J, ()> {
        let generation = self.0.failure()?.generation;
        self.1
            .wait_result(self.0.js.call(&self.0.host, "closeGeneration", &[generation]))
            .await
            .map(drop)
    }
    async fn fail(&self) -> JsResult<J> {
        self.0.fail()
    }
    fn ready(&self) -> J::Value {
        self.0.js.undefined()
    }
}

impl<J: Js> Startup<J> {
    fn call(&self, method: &str, args: &[J::Value]) -> JsResult<J> {
        invoke(self.js, &self.hooks, method, args)
    }

    fn failure(&self) -> JsResult<J, Failure<J>> {
        self.failed
            .borrow()
            .clone()
            .ok_or_else(|| self.js.error("Error", "MCP startup has no failed candidate"))
    }

    fn authorize(&self) -> JsResult<J> {
        let js = self.js;
        let failed = self.failure()?;
        let detail = js.record(&[
            ("error", failed.error),
            ("failure", failed.failure),
            ("operation", self.operation.clone()),
        ])?;
        self.call(
            "handleConnectAuthorization",
            &[self.host.clone(), failed.generation, failed.transport, detail],
        )
    }

    fn fail(&self) -> JsResult<J> {
        let js = self.js;
        let failed = self.failed.borrow().clone();
        let (error, failure) = if let Some(failed) = failed {
            (failed.error, failed.failure)
        } else {
            let message = text(
                js,
                &[
                    js.string("MCP connection '"),
                    js.get(&self.host, "serverName")?,
                    js.string("' has no transport candidate"),
                ],
            )?;
            let error = js.new_instance("Error", &[message])?;
            (error.clone(), error)
        };
        if !js.truthy(&js.get(&self.host, "closed")?) {
            js.call(&self.host, "scheduleReconnect", from_ref(&failure))?;
        }
        js.call(&self.operation, "fail", &[self.call("integrationErrorCode", &[error])?])?;
        Err(js.throw(failure))
    }

    async fn connect(&self, scope: &Scope<J>, index: J::Value) -> JsResult<J, Candidate> {
        let js = self.js;
        let attempt = js.call(
            &self.operation,
            "attempt",
            &[js.number(js.numeric(&index).unwrap_or_default() + 1.0)],
        )?;
        let generation = match generation::create(js, &self.host, &self.hooks) {
            Ok(generation) => generation,
            Err(error) => {
                let error = js.caught(error)?;
                let code = self.call("integrationErrorCode", from_ref(&error))?;
                js.call(&attempt, "fail", from_ref(&code))?;
                js.call(&self.operation, "fail", &[code])?;
                return Err(js.throw(error));
            }
        };
        js.set(&self.host, "current", &generation)?;
        let state = js.record(&[
            ("host", self.host.clone()),
            ("generation", generation.clone()),
            ("starting", js.boolean(true)),
        ])?;
        let onclose = bind_callback(js, &state, move |[state, _, _]| {
            if !js.truthy(&js.get(&state, "starting")?) {
                js.call(
                    &js.get(&state, "host")?,
                    "generationDown",
                    &[js.get(&state, "generation")?],
                )?;
            }
            Ok(js.undefined())
        })?;
        js.set(&generation, "onclose", &onclose)?;
        let mut transport = js.undefined();
        let result = async {
            let index_key = js.global_call("String", from_ref(&index))?;
            transport = js.call(&self.factories, &js.text(&index_key).unwrap_or_default(), &[])?;
            generation::start(self, scope, [&state, &generation, &transport], index).await?;
            js.call(&attempt, "success", &[])?;
            js.call(&self.operation, "success", &[])?;
            self.call("logAuthenticationSuccess", from_ref(&self.host))?;
            Ok(Candidate::Ready)
        }
        .await;
        match result {
            Ok(value) => Ok(value),
            Err(error) => self.classify(js.caught(error)?, &[attempt, state, generation, transport]),
        }
    }

    fn classify(
        &self,
        error: J::Value,
        [attempt, state, generation, transport]: &[J::Value; 4],
    ) -> JsResult<J, Candidate> {
        let js = self.js;
        js.call(attempt, "fail", &[self.call("integrationErrorCode", from_ref(&error))?])?;
        js.set(state, "starting", &js.boolean(false))?;
        self.failed.replace(Some(Failure {
            failure: self.call("errorOf", from_ref(&error))?,
            error: error.clone(),
            generation: generation.clone(),
            transport: transport.clone(),
        }));
        if js.equal(&js.get(&self.host, "current")?, generation) {
            js.set(&self.host, "current", &js.undefined())?;
        }
        let instance = |key| {
            js.call(&js.get(&self.hooks, key)?, "isInstance", from_ref(&error))
                .map(|v| js.truthy(&v))
        };
        let status = if instance("UnauthorizedError")? {
            Candidate::Authorize
        } else if instance("InsufficientScopeError")?
            || (js.is_instance(&error, &js.global_value("Error")?)?
                && js.equal(&js.get(&error, "name")?, &js.string("AbortError")))
        {
            Candidate::CloseAndFail
        } else {
            Candidate::CloseAndRetry
        };
        Ok(status)
    }
}
