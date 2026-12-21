use super::{Js, JsResult};
use crate::js_glue::callback::bind_callback;

pub(super) fn dispatch<J: Js>(js: J, args: J::Value, hooks: J::Value) -> JsResult<J> {
    let op = js.text(&js.get(&args, "0")?).unwrap_or_default();
    let mailbox = Mailbox {
        js,
        instance: js.get(&args, "1")?,
        hooks,
    };
    let first = js.get(&args, "2")?;
    match op.as_str() {
        "init" => mailbox.init(first, js.get(&args, "3")?, js.get(&args, "4")?),
        "evictsOldest" => evicts(js, &first),
        "reserve" => mailbox.reserve(first),
        "accept" => mailbox.accept(first, js.get(&args, "3")?),
        "messages" => js.call(&mailbox.hooks, "deepCloneFreeze", &[mailbox.get("records")?]),
        "clear" => mailbox.clear(),
        _ => Err(js.error("TypeError", "Unknown team mailbox command")),
    }
}

fn evicts<J: Js>(js: J, overflow: &J::Value) -> JsResult<J> {
    let evicts = js.equal(overflow, &js.string("evict-oldest"));
    if !evicts && !js.is_undefined(overflow) && !js.equal(overflow, &js.string("reject")) {
        return Err(js.error("TypeError", "mailboxOverflow must be reject or evict-oldest"));
    }
    Ok(js.boolean(evicts))
}

struct Mailbox<J: Js> {
    js: J,
    instance: J::Value,
    hooks: J::Value,
}

impl<J: Js> Mailbox<J> {
    fn get(&self, key: &str) -> JsResult<J> {
        self.js.get(&self.instance, key)
    }

    fn init(&self, count: J::Value, bytes: J::Value, evict: J::Value) -> JsResult<J> {
        let js = self.js;
        let runtime = js.call(&self.hooks, "requireTeamRuntime", &[])?;
        let budget = js.construct(
            &js.get(&runtime, "MailboxBudget")?,
            &[count.clone(), bytes.clone(), evict],
        )?;
        js.set(&self.instance, "maxMessages", &count)?;
        js.set(&self.instance, "maxBytes", &bytes)?;
        js.set(&self.instance, "records", &js.array(&[])?)?;
        js.set(&self.instance, "budget", &budget)?;
        Ok(js.undefined())
    }

    fn reserve(&self, bytes: J::Value) -> JsResult<J> {
        let js = self.js;
        let budget = self.get("budget")?;
        let count = js.call(&budget, "reserve", std::slice::from_ref(&bytes))?;
        match js.numeric(&count) {
            Some(-1.0) => return Err(self.limit("maxMessages", "-message mailbox limit")?),
            Some(-2.0) => return Err(self.limit("maxBytes", "-byte mailbox limit")?),
            Some(count) if count > 0.0 => {
                js.call(&self.get("records")?, "splice", &[js.number(0.0), js.number(count)])?;
            }
            _ => {}
        }
        let ticket = js.record(&[("mailbox", self.instance.clone()), ("bytes", bytes)])?;
        bind_callback(js, &ticket, move |[ticket, _, _]| {
            let mailbox = js.get(&ticket, "mailbox")?;
            if js.is_undefined(&mailbox) {
                return Ok(js.undefined());
            }
            js.set(&ticket, "mailbox", &js.undefined())?;
            js.call(&js.get(&mailbox, "budget")?, "release", &[js.get(&ticket, "bytes")?])?;
            Ok(js.undefined())
        })
    }

    fn limit(&self, property: &str, suffix: &str) -> JsResult<J, J::Error> {
        let js = self.js;
        let message = js.call(
            &js.string("A2A team reached its "),
            "concat",
            &[self.get(property)?, js.string(suffix)],
        )?;
        Ok(js.throw(js.new_instance("Error", &[message])?))
    }

    fn accept(&self, record: J::Value, bytes: J::Value) -> JsResult<J> {
        let js = self.js;
        js.call(&self.get("budget")?, "accept", &[bytes])?;
        js.call(&self.get("records")?, "push", &[record])?;
        Ok(js.undefined())
    }

    fn clear(&self) -> JsResult<J> {
        let js = self.js;
        js.set(&self.get("records")?, "length", &js.number(0.0))?;
        js.call(&self.get("budget")?, "clear", &[])
    }
}
