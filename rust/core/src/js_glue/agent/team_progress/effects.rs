use super::{Js, JsResult, Progress, bind_callback};
use crate::js_glue::Type;

impl<J: Js> Progress<J> {
    pub(super) fn effect(&self, effect: &str, value: J::Value, original: &J::Value) -> JsResult<J> {
        let js = self.js;
        match effect {
            "subscribe" => self.listeners(),
            "dispose" => self.dispose(),
            "owner" => self.owner(&value, original),
            "bind" => self.bind_owner(&value),
            "disarm" => self.disarm(),
            "sleep" => {
                let tick = self.reaction("tick", js.get(&value, "id")?)?;
                let clear = self.helper("hostTimer", &[js.get(&value, "delay")?, tick, js.boolean(true)])?;
                self.set("clearTimer", &clear)?;
                Ok(js.undefined())
            }
            "microtask" => {
                js.microtask(&self.reaction("settle", js.undefined())?)?;
                Ok(js.undefined())
            }
            "checkClosed" => {
                js.call(&self.signal("host")?, "throwIfAborted", &[])?;
                js.call(&self.signal("channel")?, "throwIfAborted", &[])
            }
            "checkOwner" => js.opt_call(&self.state_call("signals", "get", &[value])?, "throwIfAborted", &[]),
            "aborted" => js.opt_get(&self.state_call("signals", "get", &[value])?, "aborted"),
            "closed" => self.closed(),
            "running" => js.get(&self.host("session", &[])?, "isRunning"),
            "workers" => self.host("workers", &[]),
            "busy" => {
                let check = bind_callback(js, &self.get("host")?, move |[host, name, _]| {
                    js.call(&host, "busy", &[name])
                })?;
                js.call(&value, "some", &[check])
            }
            "now" => js.call(&js.global_value("performance")?, "now", &[]),
            "date" => self.date(value),
            "teamId" => js.get(&self.get("team")?, "id"),
            "snapshot" => self.state_call("team", "snapshot", &[]),
            "elapsed" => elapsed(js, &value),
            "emit" => self.state_call("channel", "emit", &[self.helper("deepCloneFreeze", &[value])?]),
            "property" => hint_property(js, js.get(original, "args")?, value),
            _ => Ok(js.undefined()),
        }
    }

    fn bind_owner(&self, value: &J::Value) -> JsResult<J> {
        let js = self.js;
        let signal = self.state_call("signals", "get", &[js.get(value, "owner")?])?;
        let abort = self.reaction("abort", js.get(value, "id")?)?;
        self.set("unbind", &self.listen(&signal, abort.clone())?)?;
        if js.truthy(&js.get(&signal, "aborted")?) {
            js.invoke(&abort, &js.undefined(), &[])?;
        }
        Ok(js.undefined())
    }

    fn disarm(&self) -> JsResult<J> {
        let js = self.js;
        let unbind = self.get("unbind")?;
        if !js.is_undefined(&unbind) {
            js.invoke(&unbind, &js.undefined(), &[])?;
            self.set("unbind", &js.undefined())?;
        }
        let clear = self.get("clearTimer")?;
        if !js.is_undefined(&clear) {
            js.invoke(&clear, &js.undefined(), &[])?;
        }
        Ok(js.undefined())
    }

    fn dispose(&self) -> JsResult<J> {
        let js = self.js;
        let cleanup = self.state_call("cleanup", "splice", &[js.number(0.0)])?;
        for off in js.elements(&cleanup)? {
            js.invoke(&off, &js.undefined(), &[])?;
        }
        self.state_call("signals", "clear", &[])
    }

    fn closed(&self) -> JsResult<J> {
        let js = self.js;
        let host = js.get(&self.signal("host")?, "aborted")?;
        if js.truthy(&host) {
            return Ok(host);
        }
        js.get(&self.signal("channel")?, "aborted")
    }

    fn date(&self, value: J::Value) -> JsResult<J> {
        let js = self.js;
        let now = js.call(&js.global_value("Date")?, "now", &[])?;
        let date = js.numeric(&now).unwrap_or_default() + js.numeric(&value).unwrap_or_default();
        js.call(&js.new_instance("Date", &[js.number(date)])?, "toISOString", &[])
    }
}

fn elapsed<J: Js>(js: J, value: &J::Value) -> JsResult<J> {
    let date = js.global_value("Date")?;
    let end = js.call(&date, "parse", &[js.get(value, "1")?])?;
    let start = js.call(&date, "parse", &[js.get(value, "0")?])?;
    let elapsed = js.numeric(&end).unwrap_or_default() - js.numeric(&start).unwrap_or_default();
    js.call(&js.global_value("Math")?, "max", &[js.number(0.0), js.number(elapsed)])
}

fn hint_property<J: Js>(js: J, mut args: J::Value, key: J::Value) -> JsResult<J> {
    if js.type_of(&args) == Type::String {
        let length = js.numeric(&js.get(&args, "length")?).unwrap_or_default();
        if length > 8192.0 {
            return Ok(js.undefined());
        }
        args = match js.parse(args) {
            Ok(value) => value,
            Err(error) => {
                js.caught(error)?;
                return Ok(js.undefined());
            }
        };
    }
    if js.type_of(&args) != Type::Object {
        return Ok(js.undefined());
    }
    let value = js.call(&js.global_value("Reflect")?, "get", &[args, key])?;
    if js.type_of(&value) != Type::String {
        return Ok(js.undefined());
    }
    let encoded = super::super::managed_scheduling::encode(js, value)?;
    let units = crate::js_json_utf16::units(encoded.as_str().unwrap_or_default());
    js.array(
        &units
            .into_iter()
            .take(120)
            .map(|unit| js.number(f64::from(unit)))
            .collect::<Vec<_>>(),
    )
}
