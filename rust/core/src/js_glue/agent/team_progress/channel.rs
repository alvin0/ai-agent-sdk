use super::{Js, JsResult, bind_callback};
use crate::js_glue::Type;

pub(in crate::js_glue::agent) fn dispatch<J: Js>(js: J, args: J::Value, hooks: J::Value) -> JsResult<J> {
    let op = js.text(&js.get(&args, "0")?).unwrap_or_default();
    let team = js.get(&args, "1")?;
    let mut teams = js.get(&hooks, "teams")?;
    if js.is_undefined(&teams) {
        teams = js.new_instance("WeakMap", &[])?;
        js.set(&hooks, "teams", &teams)?;
    }
    if op == "register" {
        let channel = js.get(&args, "2")?;
        let surface = js.call(&hooks, "teamSurface", std::slice::from_ref(&team))?;
        let binding = Channel::connect(js, channel, surface)?;
        js.call(&teams, "set", &[team, binding])?;
        return Ok(js.undefined());
    }
    let current = js.call(&teams, "get", &[team])?;
    if op == "activity" {
        return js.opt_call(&current, "activity", &[js.get(&args, "2")?]);
    }
    Ok(current)
}

struct Channel<J: Js> {
    js: J,
    state: J::Value,
}

impl<J: Js> Channel<J> {
    fn connect(js: J, channel: J::Value, surface: J::Value) -> JsResult<J> {
        let state = js.record(&[
            ("surface", surface),
            ("listeners", js.new_instance("Map", &[])?),
            ("pending", js.new_instance("Map", &[])?),
            ("serial", js.number(0.0)),
        ])?;
        let api = js.record(&[("channel", channel)])?;
        for method in ["watch", "activity", "deliver"] {
            let callback = bind_callback(js, &state, move |[state, first, second]| {
                let channel = Self { js, state };
                match method {
                    "watch" => channel.watch(first),
                    "activity" => channel.activity(first),
                    _ => channel.deliver(first, second),
                }
            })?;
            js.define(&api, method, &callback)?;
        }
        Ok(api)
    }

    fn get(&self, key: &str) -> JsResult<J> {
        self.js.get(&self.state, key)
    }

    fn map(&self, field: &str, method: &str, args: &[J::Value]) -> JsResult<J> {
        self.js.call(&self.get(field)?, method, args)
    }

    fn policy(&self, name: &str, input: J::Value, effect: J::Value) -> JsResult<J> {
        let js = self.js;
        js.invoke(
            &self.get("surface")?,
            &js.undefined(),
            &[js.string(name), input, effect],
        )
    }

    fn watch(&self, listener: J::Value) -> JsResult<J> {
        let js = self.js;
        let id = self.policy("channel.watch", js.undefined(), js.undefined())?;
        self.map("listeners", "set", &[id.clone(), listener])?;
        let ticket = js.record(&[("state", self.state.clone()), ("id", id)])?;
        bind_callback(js, &ticket, move |[ticket, _, _]| {
            let channel = Self {
                js,
                state: js.get(&ticket, "state")?,
            };
            let id = js.get(&ticket, "id")?;
            channel.policy("channel.unwatch", id.clone(), js.undefined())?;
            channel.map("listeners", "delete", &[id])?;
            Ok(js.undefined())
        })
    }

    fn activity(&self, event: J::Value) -> JsResult<J> {
        let js = self.js;
        let listeners = self.get("listeners")?;
        let effect = js.function(move |[_, id, _]| {
            let callback = js.call(&listeners, "get", &[id])?;
            if js.nullish(&callback) {
                return Ok(js.undefined());
            }
            js.invoke(&callback, &js.undefined(), std::slice::from_ref(&event))
        })?;
        self.policy("channel.activity", js.null(), effect)?;
        Ok(js.undefined())
    }

    fn deliver(&self, event: J::Value, observers: J::Value) -> JsResult<J> {
        let js = self.js;
        let id = js.number(js.numeric(&self.get("serial")?).unwrap_or_default() + 1.0);
        js.set(&self.state, "serial", &id)?;
        self.map("pending", "set", &[id.clone(), event])?;
        let data = js.record(&[
            ("pending", self.get("pending")?),
            ("observers", observers),
            ("sinks", js.array(&[])?),
        ])?;
        let effect = bind_callback(js, &data, move |[data, kind, value]| {
            deliver_effect(js, &data, kind, value)
        })?;
        let result = self.policy("channel.deliver", id, effect);
        if result.is_err() {
            self.map("pending", "clear", &[])?;
        }
        result
    }
}

fn deliver_effect<J: Js>(js: J, data: &J::Value, kind: J::Value, value: J::Value) -> JsResult<J> {
    if js.equal(&kind, &js.string("observers")) {
        let pending = js.get(data, "pending")?;
        js.set(
            data,
            "current",
            &js.call(&pending, "get", std::slice::from_ref(&value))?,
        )?;
        js.call(&pending, "delete", &[value])?;
        let sinks = js.invoke(&js.get(data, "observers")?, &js.undefined(), &[])?;
        js.set(data, "sinks", &sinks)?;
        return js.get(&sinks, "length");
    }
    let sinks = js.get(data, "sinks")?;
    let callback = js.call(&js.global_value("Reflect")?, "get", &[sinks.clone(), value])?;
    let result = if js.nullish(&callback) {
        js.undefined()
    } else {
        js.invoke(&callback, &sinks, &[js.get(data, "current")?])?
    };
    if js.type_of(&result) == Type::Object && js.has(&result, "then")? {
        let pending = js.call(&js.global_value("Promise")?, "resolve", &[result])?;
        js.call(&pending, "catch", &[js.function(move |_| Ok(js.undefined()))?])?;
        return Ok(js.boolean(false));
    }
    Ok(js.boolean(true))
}
