use super::{Client, Js, JsResult, callback_with};
use crate::js_glue::promise::promise;
use crate::mcp::lifecycle::{Cleanup, Pending};

impl<J: Js> Client<J> {
    pub(super) fn close_void(&self) -> JsResult<J> {
        let js = self.js;
        let report = self.public_call("closeWithReport");
        promise(js, |scope| async move {
            scope.wait_result(report).await?;
            Ok(js.undefined())
        })
    }

    pub(super) fn close_with_report(&self, options: J::Value) -> JsResult<J> {
        let js = self.js;
        let current = self.read("closeTask")?;
        if !js.is_undefined(&current) {
            return Ok(current);
        }
        let signal = if js.is_undefined(&options) {
            js.undefined()
        } else {
            js.get(&options, "signal")?
        };
        let pending = self.begin_close(signal);
        let state = self.state.clone();
        let report = promise(js, |scope| async move {
            let report = scope.wait_result(pending).await?;
            let client = Self::new(js, state)?;
            client.clear_tools()?;
            client.publish([js.string("closed"), client.attempts()?, js.undefined(), js.undefined()])?;
            let policy = client.read("policy")?;
            client.write("policy", &js.undefined())?;
            js.opt_call(&policy, "free", &[])?;
            Ok(report)
        })?;
        self.write("closeTask", &report)?;
        Ok(report)
    }

    pub(super) fn close_generation(&self, generation: J::Value) -> JsResult<J> {
        let js = self.js;
        let pending = (|| {
            let close = callback_with(js, &generation, |js, client, _| js.call(&client, "close", &[]))?;
            self.close_plan(&[close], js.undefined(), js.undefined())
        })();
        promise(js, |scope| async move {
            let report = scope.wait_result(pending).await?;
            Ok(js.boolean(js.is_undefined(&js.get(&report, "error")?)))
        })
    }

    fn close_plan(&self, tasks: &[J::Value], signal: J::Value, logger: J::Value) -> JsResult<J> {
        let js = self.js;
        let plan = js.record(&[
            ("family", self.host_field("integrationFamily")?),
            ("timeoutMs", self.read("closeTimeoutMs")?),
            ("tasks", js.array(tasks)?),
        ])?;
        if !js.is_undefined(&logger) {
            js.define(&plan, "logger", &logger)?;
        }
        if !js.is_undefined(&signal) {
            js.define(&plan, "signal", &signal)?;
        }
        self.method("executeMcpClosePlan", &[plan])
    }

    fn begin_close(&self, signal: J::Value) -> JsResult<J> {
        let js = self.js;
        self.write("closed", &js.boolean(true))?;
        js.opt_call(&self.read("policy")?, "close", &[])?;
        self.cancel_reconnect()?;
        let generation = self.read("current")?;
        self.replace_generation(js.undefined())?;
        let transport = self.terminable(&generation).unwrap_or_else(|_| js.undefined());
        let pending = self.host_field("pendingAuthorization")?;
        js.set(&self.host, "pendingAuthorization", &js.undefined())?;
        let connecting = self.read("connecting")?;
        let sync = self.host_field("syncTail")?;
        let authorization = js.opt_get(&pending, "client")?;
        let cleanup = Pending {
            active: !js.is_undefined(&generation),
            terminable: !js.is_undefined(&transport),
            separate_authorization: !js.is_undefined(&pending) && !js.equal(&authorization, &generation),
            connecting: !js.is_undefined(&connecting),
            syncing: js.numeric(&self.host_field("pendingToolSyncs")?).unwrap_or_default() > 0.0,
        };
        let mut tasks = Vec::new();
        for kind in cleanup.actions() {
            let task = match kind {
                Cleanup::Terminate => {
                    callback_with(js, &transport, |js, data, _| js.call(&data, "terminateSession", &[]))?
                }
                Cleanup::Generation => callback_with(js, &generation, |js, data, _| js.call(&data, "close", &[]))?,
                Cleanup::Authorization => {
                    callback_with(js, &authorization, |js, data, _| js.call(&data, "close", &[]))?
                }
                Cleanup::Connect => callback_with(js, &connecting, |_, promise, _| Ok(promise))?,
                Cleanup::Catalog => callback_with(js, &sync, |_, promise, _| Ok(promise))?,
            };
            tasks.push(task);
        }
        self.close_plan(&tasks, signal, js.get(&self.host_field("options")?, "logger")?)
    }

    fn terminable(&self, generation: &J::Value) -> JsResult<J> {
        let js = self.js;
        let transport = js.opt_get(generation, "transport")?;
        let constructor = js.get(&self.hooks, "StreamableHTTPClientTransport")?;
        if !js.nullish(&transport)
            && js.is_instance(&transport, &constructor)?
            && !js.is_undefined(&js.get(&transport, "sessionId")?)
        {
            Ok(transport)
        } else {
            Ok(js.undefined())
        }
    }
}
