use super::{Js, JsResult, Running, setup::Outlet};
use crate::{
    js_glue::host_effects::body::Body,
    provider_http::stream::{Packet, encode_chunk},
};
use std::rc::Rc;

#[derive(Clone, Copy, PartialEq)]
enum Command {
    Demand,
    Bytes,
    End,
    Fail,
    Wake,
}

impl Command {
    fn parse(code: Option<f64>) -> Option<Self> {
        match code? {
            0. => Some(Self::Demand),
            1. => Some(Self::Bytes),
            2. => Some(Self::End),
            3. => Some(Self::Fail),
            4. => Some(Self::Wake),
            _ => None,
        }
    }
}

impl<J: Js> Running<J> {
    pub(in crate::js_glue) fn bind_stream(self: &Rc<Self>, source: &J::Value) -> JsResult<J, ()> {
        if !self.provider.as_ref().is_some_and(|port| port.packets) {
            return Ok(());
        }
        let js = self.js;
        let weak = Rc::downgrade(self);
        let step = js.function(move |[op, value, stamp]| {
            let Some(driver) = weak.upgrade() else {
                return Ok(js.undefined());
            };
            let now = js.numeric(&stamp).unwrap_or_default();
            let command =
                Command::parse(js.numeric(&op)).ok_or_else(|| js.error("TypeError", "Invalid body command"))?;
            driver.packet(command, value, now)
        })?;
        js.set_static(source, "advanceBody", &step)
    }

    fn packet(&self, op: Command, value: J::Value, now: f64) -> JsResult<J> {
        let js = self.js;
        let (Some(out), Some(port)) = (&self.outlet, &self.provider) else {
            return Ok(js.undefined());
        };
        if self.disposed.get() || out.signal.borrow().is_some() {
            return Ok(js.undefined());
        }
        let error = if op == Command::Fail {
            let text = js.text(&self.error_json(value.clone(), None)?).unwrap_or_default();
            Some(crate::js_json_utf16::from_host(&text).map_err(|e| js.error("Error", &e.to_string()))?)
        } else {
            None
        };
        let first = if op == Command::Demand {
            self.transfer(out)?
        } else {
            None
        };
        let bytes = (op == Command::Bytes)
            .then(|| js.copy_effect_bytes(&value))
            .transpose()?;
        let mut owned = self.owned.borrow_mut();
        let Some(stream) = owned.as_mut() else {
            return Ok(js.undefined());
        };
        port.sample.set(Some(now));
        let response = if let Some(error) = error {
            stream.fail(error, now)
        } else if op == Command::Demand {
            stream.demand(first, now)
        } else if op == Command::Wake {
            if let Some(delay) = stream.wake(now) {
                port.sample.set(None);
                return Ok(js.number(delay));
            }
            Packet::External
        } else {
            stream.bytes(bytes, now)
        };
        port.sample.set(None);
        drop(owned);
        self.reply_packet(out, response)
    }

    pub(super) fn reading_body(&self) -> bool {
        self.outlet.as_ref().is_some_and(|out| out.linked.get())
            && self
                .owned
                .try_borrow()
                .is_ok_and(|task| task.as_ref().is_some_and(|stream| stream.reading()))
    }

    pub(in crate::js_glue) fn cancel_provider(&self, reason: &J::Value) -> JsResult<J, ()> {
        if self.reading_body()
            && let Some(port) = &self.provider
        {
            port.interrupt(reason)?;
        }
        self.wake()
    }

    fn transfer(&self, out: &Outlet<J>) -> JsResult<J, Option<u32>> {
        if self.pending_emits.borrow().is_empty() {
            return Ok(None);
        }
        let Some(receiver) = out.receiver.upgrade() else {
            return Ok(None);
        };
        let id = receiver.transfer()?;
        Ok(id.filter(|id| self.pending_emits.borrow_mut().remove(id)))
    }

    fn reply_packet(&self, out: &Outlet<J>, response: Packet) -> JsResult<J> {
        let js = self.js;
        match response {
            Packet::Read { body, delay } => {
                let wait = js.number(delay.map_or(-1., f64::from));
                if out.linked.replace(true) {
                    return Ok(wait);
                }
                let bodies = self.bodies.borrow();
                let Some(Body::Stream(reader)) = bodies.get(&body) else {
                    return Err(js.error("Error", "Missing provider reader"));
                };
                js.array(&[reader.reader.clone(), wait])
            }
            Packet::Chunk(chunk) => Ok(js.string(&crate::js_json_utf16::decode(encode_chunk(&chunk)))),
            Packet::External => {
                self.wake()?;
                Ok(js.undefined())
            }
        }
    }
}
