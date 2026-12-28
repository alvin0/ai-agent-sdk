use super::{Js, JsResult, Link, failed, now, policy, promise, start_operation, succeeded, text};
use crate::js_glue::promise::Scope;

// Only keep handles to the live abort signal and deadline. Context keys and
// leases are local to the Rust future, with no intermediate host record.
struct Activity<V> {
    signal: V,
    deadline: Option<V>,
    key: Option<String>,
}

impl<J: Js> Link<J> {
    pub(super) fn send(self, input: J::Value) -> JsResult<J> {
        let js = self.js;
        let link = self;
        promise(js, move |scope| async move {
            let operation = start_operation(js, &link.hooks, js.get_static(&input, "logger")?, "send")?;
            let mut activity = Activity {
                signal: js.get_static(&input, "signal")?,
                deadline: None,
                key: None,
            };
            let result = link.send_request(&scope, &input, &mut activity).await;
            let result = link.finish_send(result, &activity.signal, &operation);
            if let Some(deadline) = activity.deadline {
                js.opt_call(&deadline, "dispose", &[])?;
            }
            if let Some(key) = activity.key {
                link.contexts.borrow_mut().release(&key);
            }
            result
        })
    }

    async fn send_request(&self, scope: &Scope<J>, input: &J::Value, activity: &mut Activity<J::Value>) -> JsResult<J> {
        let js = self.js;
        js.opt_call(&js.get_static(input, "signal")?, "throwIfAborted", &[])?;
        let key = js.stringify(js.array(&[js.get_static(input, "teamId")?, js.get_static(input, "sender")?])?)?;
        let key = activity.key.insert(js.text(&key).unwrap_or_default());
        let context = self.reserve(key)?;
        let request = self.request(input, context)?;
        let deadline = super::c1s_scope::deadline(js, self.limit("timeoutMs")?, js.get_static(input, "signal")?)?;
        let deadline = activity.deadline.insert(deadline);
        activity.signal = js.get_static(deadline, "signal")?;
        let options = self.request_options(&activity.signal)?;
        let logger = js.get_static(input, "logger")?;
        let result = self.dispatch(scope, [request, options, logger]).await?;
        self.check_bytes(&result, "maxResponseBytes", "A2A response exceeds the ")?;
        let context = js.get_static(&result, "contextId")?;
        if js.numeric(&js.get_static(&context, "length")?).unwrap_or_default() > 0.0 {
            let id = js.text(&js.stringify(context)?).unwrap_or_default();
            let time = js.numeric(&now(js)?).unwrap_or_default();
            self.contexts.borrow_mut().record(key.clone(), id, time);
        }
        Ok(result)
    }

    fn finish_send(&self, result: JsResult<J>, signal: &J::Value, operation: &Option<[J::Value; 2]>) -> JsResult<J> {
        let js = self.js;
        let result = result.and_then(|result| {
            succeeded(js, operation, "success")?;
            Ok(result)
        });
        match result {
            Ok(value) => Ok(value),
            Err(error) => {
                let error = js.caught(error)?;
                self.failure(operation, &error, signal)?;
                Err(js.throw(error))
            }
        }
    }

    fn failure(&self, operation: &Option<[J::Value; 2]>, error: &J::Value, signal: &J::Value) -> JsResult<J> {
        let js = self.js;
        if js.equal(&js.opt_get_static(signal, "aborted")?, &js.boolean(true)) {
            succeeded(js, operation, "abort")
        } else {
            failed(js, &self.hooks, operation, error)
        }
    }

    fn request_options(&self, signal: &J::Value) -> JsResult<J> {
        let js = self.js;
        let options = js.record_static(&[("signal", signal.clone())])?;
        if !js.is_undefined(&self.option("serviceParameters")?) {
            js.define(&options, "serviceParameters", &self.option("serviceParameters")?)?;
        }
        Ok(options)
    }

    async fn dispatch(&self, scope: &Scope<J>, [request, options, logger]: [J::Value; 3]) -> JsResult<J> {
        let js = self.js;
        let mut streaming = self.option("streaming")?;
        if js.nullish(&streaming) {
            streaming = js.opt_get(&js.opt_get(&self.field("agentCard")?, "capabilities")?, "streaming")?;
        }
        let signal = js.get_static(&options, "signal")?;
        if !js.truthy(&streaming) {
            let input = [request, options, signal];
            let wire = scope.wait_result(self.send_unary(input)).await?;
            self.check_bytes(&wire, "maxTransportBytes", "A2A transport response exceeds the ")?;
            return normalize_reply(js, wire);
        }
        let operation = start_operation(js, &self.hooks, logger, "stream")?;
        let stream = self.send_stream(request, options);
        let result = scope.wait_result(stream).await.and_then(|result| {
            succeeded(js, &operation, "success")?;
            Ok(result)
        });
        match result {
            Ok(value) => Ok(value),
            Err(error) => {
                let error = js.caught(error)?;
                self.failure(&operation, &error, &signal)?;
                Err(js.throw(error))
            }
        }
    }

    fn send_unary(&self, [request, options, signal]: [J::Value; 3]) -> JsResult<J> {
        self.helper("sendUnary", &[self.field("client")?, request, options, signal])
    }

    fn send_stream(&self, request: J::Value, options: J::Value) -> JsResult<J> {
        let js = self.js;
        let limits = js.record_static(&[
            ("maxStreamEvents", self.limit("maxStreamEvents")?),
            ("maxStreamBytes", self.limit("maxStreamBytes")?),
            ("teardownTimeoutMs", self.limit("teardownTimeoutMs")?),
            ("onStreamEvent", self.option("onStreamEvent")?),
        ])?;
        self.helper("sendStreaming", &[self.field("client")?, request, options, limits])
    }

    fn request(&self, input: &J::Value, context: J::Value) -> JsResult<J> {
        let js = self.js;
        let capture = js.get_static(&self.hooks, "captureLinkInput")?;
        let (message, options) = if js.is_undefined(&capture) {
            self.legacy_input(input)?
        } else {
            let packet = js.invoke(&capture, &self.hooks, &[input.clone(), self.options.clone()])?;
            (js.get_static(&packet, "0")?, js.get_static(&packet, "1")?)
        };
        let sender_agent = js.get_static(&message, "senderAgentId")?;
        let request = policy(js, "request", &[message, context, options])?;
        self.add_sdk_fields(&request, sender_agent)?;
        self.check_bytes(&request, "maxRequestBytes", "A2A request exceeds the ")?;
        Ok(request)
    }

    fn legacy_input(&self, input: &J::Value) -> JsResult<J, (J::Value, J::Value)> {
        let js = self.js;
        let message_id = js.get_static(input, "messageId")?;
        let team_id = js.get_static(input, "teamId")?;
        let sender = js.get_static(input, "sender")?;
        let sender_agent = js.get_static(input, "senderAgentId")?;
        let message = js.record_static(&[
            ("messageId", message_id),
            ("teamId", team_id),
            ("sender", sender),
            ("senderAgentId", sender_agent.clone()),
            ("content", js.get_static(input, "content")?),
        ])?;
        let options = js.record_static(&[
            ("acceptedOutputModes", self.option("acceptedOutputModes")?),
            ("historyLength", self.option("historyLength")?),
        ])?;
        Ok((message, options))
    }

    fn add_sdk_fields(&self, request: &J::Value, sender_agent: J::Value) -> JsResult<J, ()> {
        let js = self.js;
        let message = js.get_static(request, "message")?;
        if !js.is_undefined(&message) {
            for part in js.elements(&js.get_static(&message, "parts")?)? {
                js.set_static(&part, "metadata", &js.undefined())?;
            }
            let metadata = js.get_static(&message, "metadata")?;
            if !js.is_undefined(&metadata) {
                js.set_static(&metadata, "senderAgentId", &sender_agent)?;
            }
        }
        let config = js.get_static(request, "configuration")?;
        if !js.is_undefined(&config) {
            js.set_static(&config, "taskPushNotificationConfig", &js.undefined())?;
        }
        Ok(())
    }

    fn reserve(&self, key: &str) -> JsResult<J> {
        let js = self.js;
        let time = js.numeric(&now(js)?).unwrap_or_default();
        let ttl = js.numeric(&self.limit("contextTtlMs")?).unwrap_or_default();
        let limit = self.limit("maxContexts")?;
        let cap = js.numeric(&limit).unwrap_or_default();
        let reserved = self.contexts.borrow_mut().reserve(key, time, (ttl, cap));
        match reserved {
            Ok(Some(id)) => js.parse(js.string(&id)),
            Ok(None) => Ok(js.undefined()),
            Err(()) => {
                let message = text(
                    js,
                    &[js.string("A2A link reached its "), limit, js.string("-context limit")],
                )?;
                Err(js.throw(js.new_instance("Error", &[message])?))
            }
        }
    }

    fn check_bytes(&self, value: &J::Value, field: &str, message: &str) -> JsResult<J, ()> {
        let js = self.js;
        let bytes = super::surface::byte_length(js, value.clone(), true)?;
        let limit = self.limit(field)?;
        if js.numeric(&bytes).unwrap_or_default() > js.numeric(&limit).unwrap_or_default() {
            let error = text(js, &[js.string(message), limit, js.string("-byte limit")])?;
            return Err(js.throw(js.new_instance("Error", &[error])?));
        }
        Ok(())
    }
}

fn normalize_reply<J: Js>(js: J, wire: J::Value) -> JsResult<J> {
    if js.nullish(&wire) {
        let kind = if js.is_undefined(&wire) { "undefined" } else { "null" };
        return Err(js.error(
            "TypeError",
            &format!("Cannot use 'in' operator to search for 'messageId' in {kind}"),
        ));
    }
    let normalized = policy(js, "normalizeResult", &[wire])?;
    js.call(&js.global_value("Object")?, "freeze", &[normalized])
}
