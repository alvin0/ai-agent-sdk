pub(super) mod channel;
mod effects;

use super::{Js, JsResult, overlay};
use crate::js_glue::callback::bind_callback;

pub(super) fn connect<J: Js>(js: J, host: J::Value, options: J::Value, hooks: J::Value) -> JsResult<J> {
    let team = js.get(&host, "team")?;
    let surface = js.call(&hooks, "teamSurface", &[])?;
    let channel = js.call(&hooks, "progressChannel", std::slice::from_ref(&team))?;
    let data = js.record(&[
        ("host", host),
        ("team", team),
        ("hooks", hooks),
        ("surface", surface),
        ("channel", channel),
        ("signals", js.new_instance("Map", &[])?),
        ("cleanup", js.array(&[])?),
    ])?;
    let progress = Progress { js, data };
    let init = js.record(&[
        (
            "options",
            if js.truthy(&options) {
                options.clone()
            } else {
                js.object()?
            },
        ),
        ("enabled", js.boolean(!js.equal(&options, &js.boolean(false)))),
        ("lead", js.get(&progress.get("host")?, "lead")?),
    ])?;
    let enabled = progress.call("init", init, js.undefined())?;
    let api = js.record(&[("enabled", enabled)])?;
    for method in ["begin", "finish", "state", "configure", "stop", "dispose"] {
        let function = bind_callback(js, &progress.data, move |[data, a, b]| {
            Progress { js, data }.action(method, a, b)
        })?;
        js.define(&api, method, &function)?;
    }
    Ok(api)
}

#[derive(Clone)]
struct Progress<J: Js> {
    js: J,
    data: J::Value,
}

impl<J: Js> Progress<J> {
    fn get(&self, key: &str) -> JsResult<J> {
        self.js.get(&self.data, key)
    }

    fn set(&self, key: &str, value: &J::Value) -> JsResult<J, ()> {
        self.js.set(&self.data, key, value)
    }

    fn host(&self, method: &str, args: &[J::Value]) -> JsResult<J> {
        self.js.call(&self.get("host")?, method, args)
    }

    fn helper(&self, method: &str, args: &[J::Value]) -> JsResult<J> {
        self.js.call(&self.get("hooks")?, method, args)
    }

    fn state_call(&self, key: &str, method: &str, args: &[J::Value]) -> JsResult<J> {
        self.js.call(&self.get(key)?, method, args)
    }

    fn call(&self, method: &str, input: J::Value, original: J::Value) -> JsResult<J> {
        let js = self.js;
        let progress = self.clone();
        let effect = js
            .function(move |[kind, value, _]| progress.effect(&js.text(&kind).unwrap_or_default(), value, &original))?;
        js.invoke(
            &self.get("surface")?,
            &js.undefined(),
            &[js.string(&format!("progress.{method}")), input, effect],
        )
    }

    fn action(&self, method: &str, a: J::Value, b: J::Value) -> JsResult<J> {
        let js = self.js;
        let (input, original) = match method {
            "begin" => (js.record(&[("managed", js.boolean(true))])?, a),
            "finish" => (js.record(&[("reason", a), ("owner", b)])?, js.undefined()),
            _ => (a, js.undefined()),
        };
        let result = self.call(method, input, original)?;
        if method == "state" {
            return self.helper("deepCloneFreeze", &[result]);
        }
        Ok(result)
    }

    fn reaction(&self, operation: &'static str, value: J::Value) -> JsResult<J> {
        let js = self.js;
        let state = js.record(&[("data", self.data.clone()), ("value", value)])?;
        bind_callback(js, &state, move |[state, _, _]| {
            let progress = Self {
                js,
                data: js.get(&state, "data")?,
            };
            progress.call(operation, js.get(&state, "value")?, js.undefined())
        })
    }

    fn listeners(&self) -> JsResult<J> {
        let js = self.js;
        let team = self.get("team")?;
        let activity = bind_callback(js, &self.data, move |[data, event, _]| {
            let current = Self { js, data };
            current.activity(event)
        })?;
        let timeline = bind_callback(js, &self.data, move |[data, event, _]| {
            if !js.equal(&js.get(&event, "type")?, &js.string("team-timeline")) {
                return Ok(js.undefined());
            }
            Self { js, data }.call("timeline", event, js.undefined())
        })?;
        let activity_off = self.helper("watchProgressActivity", &[team.clone(), activity])?;
        let timeline_off = js.call(&team, "subscribe", &[timeline])?;
        let closed = self.listen(&self.signal("host")?, self.reaction("stop", js.string("closed"))?)?;
        let disposed = self.listen(&self.signal("channel")?, self.reaction("dispose", js.undefined())?)?;
        self.state_call("cleanup", "push", &[activity_off, timeline_off, closed, disposed])
    }

    fn activity(&self, event: J::Value) -> JsResult<J> {
        let js = self.js;
        let projected = overlay(js, event.clone(), &[])?;
        for (tag, key) in [("tool", "args"), ("invocation", "signal")] {
            if js.equal(&js.get(&event, "kind")?, &js.string(tag)) {
                js.set(&projected, key, &js.undefined())?;
            }
        }
        self.call("activity", projected, event)
    }

    fn listen(&self, signal: &J::Value, listener: J::Value) -> JsResult<J> {
        let js = self.js;
        js.listen(signal, &listener)?;
        let data = js.record(&[("signal", signal.clone()), ("listener", listener)])?;
        bind_callback(js, &data, move |[data, _, _]| {
            js.unlisten(&js.get(&data, "signal")?, &js.get(&data, "listener")?)?;
            Ok(js.undefined())
        })
    }

    fn signal(&self, source: &str) -> JsResult<J> {
        self.js.get(&self.get(source)?, "signal")
    }

    fn owner(&self, value: &J::Value, original: &J::Value) -> JsResult<J> {
        let js = self.js;
        let signal = if js.is_instance(original, &js.global_value("AbortSignal")?)? {
            original.clone()
        } else {
            js.get(original, "signal")?
        };
        let id = js.get(value, "id")?;
        self.state_call("signals", "clear", &[])?;
        self.state_call("signals", "set", &[id.clone(), signal.clone()])?;
        if !js.truthy(&js.get(value, "managed")?) {
            let state = js.record(&[("data", self.data.clone()), ("id", id), ("signal", signal)])?;
            let finish = bind_callback(js, &state, move |[state, _, _]| finish(js, &state))?;
            let idle = js.call(&self.host("session", &[])?, "whenIdle", &[])?;
            js.call(&idle, "then", &[finish.clone(), finish])?;
        }
        Ok(js.undefined())
    }
}

fn finish<J: Js>(js: J, state: &J::Value) -> JsResult<J> {
    let aborted = js.truthy(&js.get(&js.get(state, "signal")?, "aborted")?);
    let data = js.get(state, "data")?;
    let input = js.record(&[
        ("owner", js.get(state, "id")?),
        ("reason", js.string(if aborted { "aborted" } else { "run-ended" })),
    ])?;
    Progress { js, data }.call("finish", input, js.undefined())
}
