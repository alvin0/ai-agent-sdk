mod message;

use super::{Js, JsResult};
use crate::js_glue::promise::{Scope, promise};

pub(super) fn dispatch<J: Js>(js: J, args: J::Value, hooks: J::Value) -> JsResult<J> {
    let op = js.text(&js.get(&args, "0")?).unwrap_or_default();
    let first = js.get(&args, "1")?;
    let second = js.get(&args, "2")?;
    match op.as_str() {
        "deliver" => {
            let delivery = Delivery {
                js,
                request: first,
                host: second,
                hooks,
            };
            promise(js, |scope| delivery.send(scope))
        }
        "mode" => message::mode(js, &hooks, [first, second, js.get(&args, "3")?]),
        "frame" => message::frame(js, &hooks, [first, second, js.get(&args, "3")?, js.get(&args, "4")?]),
        "record" => message::record(js, &hooks, [first, second, js.get(&args, "3")?]),
        _ => Err(js.error("TypeError", "Unknown team delivery command")),
    }
}

struct Delivery<J: Js> {
    js: J,
    request: J::Value,
    host: J::Value,
    hooks: J::Value,
}

struct Frame<V> {
    sender: V,
    target: V,
    id: V,
    mode: V,
    blocks: V,
    bytes: V,
}

impl<J: Js> Delivery<J> {
    async fn send(self, scope: Scope<J>) -> JsResult<J> {
        let js = self.js;
        js.opt_call(&js.get(&self.request, "signal")?, "throwIfAborted", &[])?;
        let sender = self.host("requireLocalMember", &[js.get(&self.request, "from")?])?;
        let target = self.host("requireAddress", &[js.get(&self.request, "target")?])?;
        let mode = message::mode(js, &self.hooks, [sender.clone(), target.clone(), self.request.clone()])?;
        let id = self.helper("newMessageId", &[])?;
        let frame = message::frame(
            js,
            &self.hooks,
            [
                id.clone(),
                sender.clone(),
                self.request.clone(),
                js.get(&self.host, "maxMessageBytes")?,
            ],
        )?;
        let frame = Frame {
            sender,
            target,
            id,
            mode,
            blocks: js.get(&frame, "framed")?,
            bytes: js.get(&frame, "contentBytes")?,
        };
        let mut bytes = js.numeric(&frame.bytes).unwrap_or_default();
        if js.equal(&js.get(&frame.target, "kind")?, &js.string("remote")) {
            bytes += js
                .numeric(&js.get(&self.host, "maxLinkedResultBytes")?)
                .unwrap_or_default();
        }
        let mailbox = js.get(&self.host, "mailbox")?;
        let release = js.call(&mailbox, "reserve", &[js.number(bytes)])?;
        let result = self.deliver(&scope, frame).await;
        js.invoke(&release, &js.undefined(), &[])?;
        result
    }

    async fn deliver(&self, scope: &Scope<J>, frame: Frame<J::Value>) -> JsResult<J> {
        let js = self.js;
        let result = if js.equal(&js.get(&frame.target, "kind")?, &js.string("local")) {
            self.inject(&frame)?;
            js.undefined()
        } else {
            let input = self.remote_request(&frame)?;
            scope
                .wait_result(self.host("dispatchRemote", &[frame.target.clone(), input]))
                .await?
        };
        self.accept(frame, result)
    }

    fn inject(&self, frame: &Frame<J::Value>) -> JsResult<J, ()> {
        let js = self.js;
        let producer = self.helper("managedTeamNoticeProducer", std::slice::from_ref(&self.request))?;
        let source = if js.is_undefined(&producer) {
            self.source(frame, true)?
        } else {
            js.record(&[("kind", js.string("app")), ("producer", producer)])?
        };
        let message = self.helper(
            "createUserMessage",
            &[js.record(&[("source", source), ("content", frame.blocks.clone())])?],
        )?;
        let seq = js.call(&js.get(&frame.target, "session")?, "inject", &[message])?;
        if js.equal(&frame.mode, &js.string("wakeup")) {
            self.host("scheduleWake", &[frame.target.clone(), seq])?;
        }
        Ok(())
    }

    fn source(&self, frame: &Frame<J::Value>, local: bool) -> JsResult<J> {
        let js = self.js;
        let source = js.object()?;
        if local {
            js.set(&source, "kind", &js.string("agent-message"))?;
        }
        for (key, value) in [
            ("teamId", js.get(&self.host, "teamId")?),
            ("messageId", frame.id.clone()),
            ("sender", js.get(&frame.sender, "name")?),
            ("senderAgentId", message::local_id(js, &frame.sender)?),
        ] {
            js.set(&source, key, &value)?;
        }
        Ok(source)
    }

    fn remote_request(&self, frame: &Frame<J::Value>) -> JsResult<J> {
        let js = self.js;
        let input = self.source(frame, false)?;
        js.set(&input, "content", &frame.blocks)?;
        if !js.is_undefined(&js.get(&self.request, "signal")?) {
            js.set(&input, "signal", &js.get(&self.request, "signal")?)?;
        }
        Ok(input)
    }

    fn accept(&self, frame: Frame<J::Value>, result: J::Value) -> JsResult<J> {
        let js = self.js;
        let identity = js.record(&[
            ("id", frame.id.clone()),
            ("teamId", js.get(&self.host, "teamId")?),
            ("sender", frame.sender),
            ("target", frame.target.clone()),
        ])?;
        let payload = js.record(&[("framed", frame.blocks), ("result", result.clone())])?;
        let record = message::record(js, &self.hooks, [identity, frame.mode.clone(), payload])?;
        let mut bytes = js.numeric(&frame.bytes).unwrap_or_default();
        if !js.is_undefined(&result) {
            bytes += js
                .numeric(&self.helper("byteLength", std::slice::from_ref(&result))?)
                .unwrap_or_default();
        }
        js.call(
            &js.get(&self.host, "mailbox")?,
            "accept",
            &[record.clone(), js.number(bytes)],
        )?;
        self.host(
            "emit",
            &[js.record(&[
                ("type", js.string("message-accepted")),
                ("message", self.helper("deepCloneFreeze", &[record])?),
            ])?],
        )?;
        let reply = js.record(&[
            ("messageId", frame.id),
            ("status", js.string("accepted")),
            ("delivery", frame.mode),
            ("target", js.get(&frame.target, "name")?),
        ])?;
        if !js.is_undefined(&result) {
            js.define(&reply, "result", &result)?;
        }
        self.helper("deepCloneFreeze", &[reply])
    }

    fn host(&self, method: &str, args: &[J::Value]) -> JsResult<J> {
        self.js.call(&self.host, method, args)
    }

    fn helper(&self, method: &str, args: &[J::Value]) -> JsResult<J> {
        self.js.call(&self.hooks, method, args)
    }
}
