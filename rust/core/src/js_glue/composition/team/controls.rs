use super::{Js, JsResult, Team, Type, callback_with, freeze};

impl<J: Js> Team<J> {
    pub(super) fn run(&self, name: J::Value, input: J::Value, raw: J::Value) -> JsResult<J> {
        let js = self.js;
        self.assert_active()?;
        if js.type_of(&input) != Type::String {
            return Err(js.error("TypeError", "Runtime team input must be a string"));
        }
        let options = self.hook("captureInvocationOptions", &[raw, self.field("host", "selection")?])?;
        let session = self.session(name)?;
        let owner_signal = self.field("lifecycle", "signal")?;
        let signal = js.get_static(&options, "signal")?;
        let signal = if js.is_undefined(&signal) {
            owner_signal
        } else {
            js.combine_abort_signals(&[signal, owner_signal])?
        };
        let data = js.array(&[session, input, options])?;
        let run = callback_with(js, &data, |js, data, args| {
            let lease = args.first().cloned().unwrap_or_else(|| js.undefined());
            let lease_signal = js.get_static(&lease, "signal")?;
            let options = js.object()?;
            js.spread(&options, js.get_static(&data, "2")?)?;
            js.set_static(&options, "signal", &lease_signal)?;
            js.call(
                &js.get_static(&data, "0")?,
                "run",
                &[js.get_static(&data, "1")?, options],
            )
        })?;
        let running = self.execute(js.record_static(&[("signal", signal)])?, run)?;
        self.track(&running)?;
        Ok(running)
    }

    fn track(&self, running: &J::Value) -> JsResult<J, ()> {
        let js = self.js;
        let noop = self.noop()?;
        let settled = js.call_static(running, "then", &[noop.clone(), noop])?;
        self.call("activeRuns", "add", std::slice::from_ref(&settled))?;
        let data = js.array(&[self.get("activeRuns")?, settled.clone()])?;
        let remove = callback_with(js, &data, |js, data, _| {
            js.call(&js.get_static(&data, "0")?, "delete", &[js.get_static(&data, "1")?])
        })?;
        js.call_static(&settled, "finally", &[remove])?;
        Ok(())
    }

    fn execute(&self, options: J::Value, work: J::Value) -> JsResult<J> {
        self.call(
            "operations",
            "execute",
            &[self.js.string("team-operation"), options, work],
        )
    }

    pub(super) fn send(&self, raw: J::Value) -> JsResult<J> {
        let js = self.js;
        self.assert_active()?;
        let source = self.hook("objectValue", &[raw])?;
        let keys = js.call(&js.global_value("Reflect")?, "ownKeys", std::slice::from_ref(&source))?;
        if js.elements(&keys)?.iter().any(|key| !message_field(js, key)) {
            return Err(js.error("TypeError", "Runtime team message contains unsupported fields"));
        }
        let signal = self.hook("optionalAbortSignal", &[self.own(&source, "signal", false)?])?;
        let delivery = self.own(&source, "delivery", false)?;
        let request = js.record_static(&[
            ("from", self.hook("memberName", &[self.own(&source, "from", true)?])?),
            (
                "target",
                self.hook("memberName", &[self.own(&source, "target", true)?])?,
            ),
            ("message", self.own(&source, "message", true)?),
        ])?;
        let wake = js.equal(&delivery, &js.string("wakeup"));
        self.put_defined(&request, "delivery", delivery)?;
        self.put_defined(&request, "signal", signal.clone())?;
        let data = js.array(&[self.get("team")?, freeze(js, request)?])?;
        let send = callback_with(js, &data, |js, data, args| {
            let request = js.object()?;
            js.spread(&request, js.get_static(&data, "1")?)?;
            let lease = args.first().cloned().unwrap_or_else(|| js.undefined());
            js.set_static(&request, "signal", &js.get_static(&lease, "signal")?)?;
            js.call(&js.get_static(&data, "0")?, "sendMessage", &[request])
        })?;
        let operation = js.object()?;
        self.put_defined(&operation, "signal", signal)?;
        let sent = self.execute(operation, send)?;
        if !wake {
            return Ok(sent);
        }
        // Let the accepted peer enter runPending before a subsequent lead run.
        let receipt = crate::js_glue::promise::promise(js, |job| async move {
            let receipt = job.wait_result(Ok(sent)).await?;
            let turns = crate::js_glue::promise::turns::Turns::new();
            for _ in 0..36 {
                turns.checkpoint(&job).await?;
            }
            Ok(receipt)
        })?;
        // The caller can look at the result later, for example after it closed the runtime.
        js.call_static(&receipt, "catch", &[self.noop()?])?;
        Ok(receipt)
    }

    pub(super) fn link(&self, raw: J::Value) -> JsResult<J> {
        let js = self.js;
        self.assert_active()?;
        let options = self.link_options(raw)?;
        let unlink = self.call("team", "linkAgent", &[options])?;
        let active = js.record_static(&[("unlink", unlink), ("active", js.boolean(true))])?;
        callback_with(js, &active, |js, data, _| {
            if js.truthy(&js.get_static(&data, "active")?) {
                js.invoke(&js.get_static(&data, "unlink")?, &js.undefined(), &[])?;
                js.set_static(&data, "active", &js.boolean(false))?;
            }
            Ok(js.undefined())
        })
    }

    fn link_options(&self, raw: J::Value) -> JsResult<J> {
        let js = self.js;
        let source = self.hook("objectValue", &[raw])?;
        let name = self.hook("memberName", &[self.own(&source, "name", true)?])?;
        let description = self.own(&source, "description", false)?;
        let transport = self.hook("objectValue", &[self.own(&source, "transport", true)?])?;
        let identity_limit = self.field("hooks", "identityBytes")?;
        let protocol = self.hook(
            "boundedText",
            &[self.own(&transport, "protocol", true)?, identity_limit.clone()],
        )?;
        let agent_id = self.hook("boundedText", &[self.own(&transport, "agentId", true)?, identity_limit])?;
        let send = self.hook("capturedMethod", &[transport, js.string("send")])?;
        let logger = js.call(
            &self.field("host", "observation")?,
            "logger",
            &[js.record_static(&[
                ("scope", js.string("sdk.team.transport")),
                (
                    "fields",
                    js.record_static(&[("teamId", self.field("team", "id")?), ("member", name.clone())])?,
                ),
            ])?],
        )?;
        let options = js.record_static(&[("name", name)])?;
        if !js.is_undefined(&description) {
            let description = self.hook("boundedText", &[description, js.number(8_192.0)])?;
            js.define(&options, "description", &description)?;
        }
        let transport = js.record_static(&[
            ("protocol", protocol),
            ("agentId", agent_id),
            ("send", send_with_logger(js, send, logger)?),
        ])?;
        js.define(&options, "transport", &freeze(js, transport)?)?;
        freeze(js, options)
    }

    fn own(&self, source: &J::Value, key: &str, required: bool) -> JsResult<J> {
        self.hook(
            "ownData",
            &[source.clone(), self.js.string(key), self.js.boolean(required)],
        )
    }
}

fn message_field<J: Js>(js: J, value: &J::Value) -> bool {
    js.text(value)
        .is_some_and(|value| matches!(value.as_str(), "from" | "target" | "message" | "delivery" | "signal"))
}

fn send_with_logger<J: Js>(js: J, send: J::Value, logger: J::Value) -> JsResult<J> {
    let data = js.array(&[send, logger])?;
    callback_with(js, &data, |js, data, args| {
        let input = js.object()?;
        js.spread(&input, args.first().cloned().unwrap_or_else(|| js.undefined()))?;
        js.set_static(&input, "logger", &js.get_static(&data, "1")?)?;
        js.invoke(&js.get_static(&data, "0")?, &js.undefined(), &[input])
    })
}
