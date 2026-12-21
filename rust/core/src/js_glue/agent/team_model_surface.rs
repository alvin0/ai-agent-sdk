mod tools;

use super::{Js, JsResult};
use crate::js_glue::{callback::bind_callback, promise::promise, team_signals::abortable};

pub(super) fn connect<J: Js>(js: J, host: J::Value, hooks: J::Value) -> JsResult<J> {
    let team = js.get(&host, "team")?;
    let surface = js.call(&hooks, "teamSurface", std::slice::from_ref(&team))?;
    let data = js.record(&[("host", host), ("hooks", hooks), ("team", team), ("surface", surface)])?;
    let surface = Surface { js, data };
    let legacy = surface.port(true)?;
    let port = surface.port(false)?;
    js.record(&[("legacyPort", legacy), ("port", port)])
}

#[derive(Clone)]
struct Surface<J: Js> {
    js: J,
    data: J::Value,
}

impl<J: Js> Surface<J> {
    fn get(&self, key: &str) -> JsResult<J> {
        self.js.get(&self.data, key)
    }

    fn host(&self, method: &str, args: &[J::Value]) -> JsResult<J> {
        self.js.call(&self.get("host")?, method, args)
    }

    fn team(&self, method: &str, args: &[J::Value]) -> JsResult<J> {
        self.js.call(&self.get("team")?, method, args)
    }

    fn helper(&self, method: &str, args: &[J::Value]) -> JsResult<J> {
        self.js.call(&self.get("hooks")?, method, args)
    }

    fn policy(&self, operation: &str, args: J::Value, effect: J::Value) -> JsResult<J> {
        let js = self.js;
        js.invoke(
            &self.get("surface")?,
            &js.undefined(),
            &[js.string(operation), args, effect],
        )
    }

    fn port(&self, legacy: bool) -> JsResult<J> {
        let js = self.js;
        let port = js.object()?;
        for method in ["observeInvocation", "attach", "toolsFor", "instructionsFor"] {
            let callback = bind_callback(js, &self.data, move |[data, a, b]| {
                Surface { js, data }.dispatch(method, legacy, [a, b])
            })?;
            js.set(&port, method, &callback)?;
        }
        Ok(port)
    }

    fn dispatch(&self, method: &str, legacy: bool, [a, b]: [J::Value; 2]) -> JsResult<J> {
        let js = self.js;
        match method {
            "observeInvocation" => self.team(method, &[a, b]),
            "attach" if legacy => self.team(method, &[a, b]),
            "attach" => self.attach(a, b),
            "toolsFor" if legacy => self.team(method, &[a, b, self.wait_callback()?]),
            "toolsFor" => self.tools(a, b),
            _ if legacy => self.team(method, &[a]),
            _ => self.policy("instructions", a, js.undefined()),
        }
    }

    fn attach(&self, session: J::Value, options: J::Value) -> JsResult<J> {
        let js = self.js;
        let options = if js.is_undefined(&options) {
            js.object()?
        } else {
            options
        };
        self.team("attach", &[session.clone(), options.clone()])?;
        let name = js.get(&options, "name")?;
        let name = if js.nullish(&name) {
            js.get(&js.get(&session, "definition")?, "id")?
        } else {
            name
        };
        let options = js.record(&[
            ("role", js.get(&options, "role")?),
            ("instructions", js.get(&options, "instructions")?),
        ])?;
        let conversation = js.get(&session, "conversationId")?;
        let names = js.function(move |[member, _, _]| js.get(&member, "name"))?;
        let names = js.call(&self.team("members", &[])?, "map", &[names])?;
        self.policy(
            "attach",
            js.record(&[
                ("name", name),
                ("options", options),
                ("conversationId", conversation),
                ("members", names),
            ])?,
            js.undefined(),
        )?;
        Ok(js.undefined())
    }

    fn wait_callback(&self) -> JsResult<J> {
        let js = self.js;
        bind_callback(js, &self.data, move |[data, target, signal]| {
            Self { js, data }.wait_worker(target, signal)
        })
    }

    fn wait_worker(self, target: J::Value, signal: J::Value) -> JsResult<J> {
        let js = self.js;
        promise(js, |scope| async move {
            let input = js.get(&self.get("host")?, "input")?;
            scope
                .wait_result(js.call(&input, "whenIdle", &[target.clone(), signal.clone()]))
                .await?;
            let worker = self.host("worker", &[target])?;
            if js.truthy(&worker) && !js.truthy(&js.get(&worker, "settledComplete")?) {
                scope
                    .wait_result(abortable(js, js.get(&worker, "settled")?, &signal))
                    .await?;
            }
            Ok(js.undefined())
        })
    }
}
