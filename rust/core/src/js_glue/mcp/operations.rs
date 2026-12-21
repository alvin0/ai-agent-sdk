use super::{Client, Js, JsResult, callback_with, from_ref, policy, text};
use crate::js_glue::{
    Type,
    promise::{Scope, promise},
};

impl<J: Js> Client<J> {
    pub(super) fn with_client(&self, operation: J::Value) -> JsResult<J> {
        let js = self.js;
        let generation = self.read("current")?;
        if js.is_undefined(&generation) {
            return js.call(&js.global_value("Promise")?, "reject", &[self.not_connected()?]);
        }
        let timeout = self.host_field("operationTimeoutMs")?;
        let message = text(
            js,
            &[
                js.string("MCP operation on '"),
                self.name()?,
                js.string("' exceeded "),
                timeout.clone(),
                js.string("ms"),
            ],
        )?;
        let recover = crate::js_glue::callback::bind_callback(js, &self.state, move |[state, captured, error]| {
            let client = Self::new(js, state)?;
            if !client.timed_out(&error)? || !js.equal(&client.read("current")?, &captured) {
                return Err(js.throw(error));
            }
            let current = captured.clone();
            promise(js, |scope| async move {
                client.recover_timeout(scope, current, &error).await?;
                Err(js.throw(error))
            })
        })?;
        self.method("callClient", &[generation, operation, timeout, message, recover])
    }

    async fn recover_timeout(&self, scope: Scope<J>, generation: J::Value, error: &J::Value) -> JsResult<J, ()> {
        self.replace_generation(self.js.undefined())?;
        self.clear_tools()?;
        scope.wait_result(self.close_generation(generation)).await?;
        if !self.closed()? {
            self.schedule_reconnect(error.clone())?;
        }
        Ok(())
    }

    fn timed_out(&self, error: &J::Value) -> JsResult<J, bool> {
        let js = self.js;
        if !matches!(js.type_of(error), Type::Object | Type::Function) {
            return Ok(false);
        }
        js.is_instance(error, &js.get(&self.hooks, "McpOperationTimeoutError")?)
    }

    pub(super) fn refresh_tools(&self, options: J::Value) -> JsResult<J> {
        let js = self.js;
        let generation = self.read("current")?;
        if js.is_undefined(&generation) {
            return js.call(&js.global_value("Promise")?, "reject", &[self.not_connected()?]);
        }
        let signal = if js.is_undefined(&options) {
            js.undefined()
        } else {
            js.get(&options, "signal")?
        };
        let hooks = self.host_field("catalogHooks")?;
        let inputs = [self.host.clone(), generation, js.undefined(), signal];
        if js.is_undefined(&hooks) {
            // A public refresh can race the first handshake.
            self.method("enqueueToolSync", &inputs)
        } else {
            super::surface_catalog::enqueue_tool_sync(js, hooks, inputs)
        }
    }

    pub(super) fn finish_oauth(&self, params: J::Value, options: J::Value) -> JsResult<J> {
        let js = self.js;
        let state = self.state.clone();
        promise(js, |scope| async move {
            let client = Self::new(js, state)?;
            let authorization = client.host_field("pendingAuthorization")?;
            client.check_oauth(&params, &options, &authorization)?;
            if js.is_undefined(&authorization) {
                return Ok(js.undefined());
            }
            let callbacks = client.oauth_callbacks(params, options, authorization)?;
            scope
                .wait_result(client.method("runMcpTask", &[js.string("finishOAuth"), js.object()?, callbacks]))
                .await?;
            Ok(js.undefined())
        })
    }

    fn check_oauth(&self, params: &J::Value, options: &J::Value, pending: &J::Value) -> JsResult<J, ()> {
        let js = self.js;
        let ready = !self.closed()? && !js.is_undefined(pending);
        let matches = ready
            && !js.equal(&js.get(&js.get(options, "expectedState")?, "length")?, &js.number(0.0))
            && js.equal(
                &js.call(params, "get", &[js.string("state")])?,
                &js.get(options, "expectedState")?,
            );
        let denied = matches && js.truthy(&js.call(params, "has", &[js.string("error")])?);
        policy(
            js,
            "oauthCallback",
            js.record(&[
                ("serverName", self.name()?),
                ("closed", js.boolean(self.closed()?)),
                ("pending", js.boolean(!js.is_undefined(pending))),
                ("matches", js.boolean(matches)),
                ("denied", js.boolean(denied)),
            ])?,
        )?;
        Ok(())
    }

    fn oauth_callbacks(&self, params: J::Value, options: J::Value, pending: J::Value) -> JsResult<J> {
        let js = self.js;
        let logger = js.get(&self.host_field("options")?, "logger")?;
        let operation = self.method(
            "beginIntegrationOperation",
            &[logger, self.host_field("integrationFamily")?, js.string("authenticate")],
        )?;
        let attempt = js.call(&operation, "attempt", &[js.number(1.0)])?;
        js.set(&self.host, "pendingAuthorization", &js.undefined())?;
        let callbacks = js.new_instance("Map", &[])?;
        let data = js.record(&[
            ("state", self.state.clone()),
            ("params", params),
            ("options", options),
            ("pending", pending),
            ("attempt", attempt),
            ("operation", operation),
        ])?;
        let work = callback_with(js, &data, |js, data, _| {
            promise(js, |scope| async move {
                let client = Self::new(js, js.get(&data, "state")?)?;
                let exchange = client.exchange(&data);
                let result = scope.wait_result(exchange).await;
                client.finish_exchange(&data, result)
            })
        })?;
        let close = callback_with(js, &data, |js, data, _| {
            let client = Self::new(js, js.get(&data, "state")?)?;
            client.close_generation(js.get(&js.get(&data, "pending")?, "client")?)
        })?;
        let reconnect = self.with_callback(|client, _| client.public_call("connect"))?;
        for (key, callback) in [
            ("exchangeAuthorization", work),
            ("closeAuthorization", close),
            ("reconnectAuthorized", reconnect),
        ] {
            js.call(&callbacks, "set", &[js.string(key), callback])?;
        }
        Ok(callbacks)
    }

    fn exchange(&self, data: &J::Value) -> JsResult<J> {
        let js = self.js;
        let finish = callback_with(js, data, |js, data, _| {
            let transport = js.get(&js.get(&data, "pending")?, "transport")?;
            js.call(&transport, "finishAuth", &[js.get(&data, "params")?])
        })?;
        let timeout = self.host_field("operationTimeoutMs")?;
        let message = text(
            js,
            &[
                js.string("MCP OAuth callback exceeded "),
                timeout.clone(),
                js.string("ms"),
            ],
        )?;
        let signal = js.get(&js.get(data, "options")?, "signal")?;
        self.method("withAbortTimeout", &[finish, timeout, message, signal])
    }

    fn finish_exchange(&self, data: &J::Value, result: JsResult<J>) -> JsResult<J> {
        let js = self.js;
        let attempt = js.get(data, "attempt")?;
        let operation = js.get(data, "operation")?;
        let failure = result.and_then(|_| {
            js.call(&attempt, "success", &[])?;
            js.call(&operation, "success", &[])
        });
        let Err(error) = failure else { return Ok(js.undefined()) };
        let error = js.caught(error)?;
        let code = self.method("integrationErrorCode", from_ref(&error))?;
        js.call(&attempt, "fail", from_ref(&code))?;
        js.call(&operation, "fail", &[code])?;
        let failure = self.method("errorOf", &[error])?;
        self.publish([js.string("failed"), self.attempts()?, failure.clone(), js.undefined()])?;
        Err(js.throw(failure))
    }
}
