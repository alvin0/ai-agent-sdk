mod job;

use super::{Js, JsResult};
use crate::js_glue::{callback::bind_callback, promise::promise, team_signals::abortable};

pub(super) fn open<J: Js>(js: J, host: J::Value, hooks: J::Value) -> JsResult<J> {
    let surface = js.call(&hooks, "teamSurface", &[js.get(&host, "team")?])?;
    let state = js.record(&[
        ("host", host),
        ("hooks", hooks),
        ("surface", surface),
        ("jobs", js.new_instance("Map", &[])?),
    ])?;
    let api = js.object()?;
    for method in ["outstanding", "cancel", "whenIdle"] {
        let function = bind_callback(js, &state, move |[state, target, signal]| {
            let input = Input { js, state };
            match method {
                "outstanding" => input.outstanding(),
                "cancel" => input.cancel(target),
                _ => input.when_idle(target, signal),
            }
        })?;
        js.set(&api, method, &function)?;
    }
    let enqueue = js.function5(move |[state, from, target, message, interrupt]| {
        Input { js, state }.enqueue([from, target, message, interrupt])
    })?;
    js.set(&api, "enqueue", &js.bind_private(&enqueue, &[js.undefined(), state])?)?;
    Ok(api)
}

#[derive(Clone)]
struct Input<J: Js> {
    js: J,
    state: J::Value,
}

impl<J: Js> Input<J> {
    fn get(&self, field: &str) -> JsResult<J> {
        self.js.get(&self.state, field)
    }

    fn option(&self, field: &str) -> JsResult<J> {
        self.js.get(&self.get("host")?, field)
    }

    fn helper(&self, name: &str, args: &[J::Value]) -> JsResult<J> {
        self.js.call(&self.get("hooks")?, name, args)
    }

    fn host(&self, name: &str, args: &[J::Value]) -> JsResult<J> {
        self.js.call(&self.get("host")?, name, args)
    }

    fn team(&self, name: &str, args: &[J::Value]) -> JsResult<J> {
        self.js.call(&self.option("team")?, name, args)
    }

    fn map(&self, name: &str, args: &[J::Value]) -> JsResult<J> {
        self.js.call(&self.get("jobs")?, name, args)
    }

    fn surface(&self, op: &str, input: J::Value, effect: J::Value) -> JsResult<J> {
        let js = self.js;
        js.invoke(&self.get("surface")?, &js.undefined(), &[js.string(op), input, effect])
    }

    fn current(&self, target: J::Value) -> JsResult<J> {
        let js = self.js;
        let query = js.record(&[("target", target)])?;
        self.map("get", &[self.surface("input.get", query, js.undefined())?])
    }

    fn outstanding(&self) -> JsResult<J> {
        let js = self.js;
        let active = self.surface("input.outstanding", js.undefined(), js.undefined())?;
        let entries = js.call(&js.global_value("Object")?, "entries", &[active])?;
        let jobs = js
            .elements(&entries)?
            .into_iter()
            .map(|pair| {
                let job = self.map("get", &[js.get(&pair, "1")?])?;
                js.record(&[("name", js.get(&pair, "0")?), ("settled", js.get(&job, "settled")?)])
            })
            .collect::<JsResult<J, Vec<_>>>()?;
        js.array(&jobs)
    }

    fn cancel(&self, target: J::Value) -> JsResult<J> {
        let js = self.js;
        let controller = js.opt_get(&self.current(target)?, "controller")?;
        js.opt_call(&controller, "abort", &[])
    }

    fn when_idle(self, target: J::Value, signal: J::Value) -> JsResult<J> {
        promise(self.js, |scope| self.join(scope, target, signal))
    }

    async fn join(self, scope: crate::js_glue::promise::Scope<J>, target: J::Value, signal: J::Value) -> JsResult<J> {
        let js = self.js;
        loop {
            let job = self.current(target.clone())?;
            if !js.is_undefined(&job) {
                scope
                    .wait_result(abortable(js, js.get(&job, "settled")?, &signal))
                    .await?;
            }
            scope
                .wait_result(self.team("whenIdle", &[target.clone(), signal.clone()]))
                .await?;
            if !js.truthy(&self.current(target.clone())?) {
                return Ok(js.undefined());
            }
        }
    }

    fn enqueue(&self, [from, target, message, interrupt]: [J::Value; 4]) -> JsResult<J> {
        let js = self.js;
        js.call(&self.option("signal")?, "throwIfAborted", &[])?;
        let input = js.record(&[
            ("from", from.clone()),
            ("target", target.clone()),
            ("interrupt", interrupt.clone()),
            ("limit", self.option("maxPendingInputs")?),
        ])?;
        let data = js.record(&[
            ("from", from),
            ("target", target),
            ("message", message),
            ("interrupt", interrupt),
        ])?;
        let state = self.clone();
        let effect = js.function(move |[kind, plan, _]| state.admit(&data, &kind, plan))?;
        self.surface("input.admit", input, effect)?;
        Ok(js.undefined())
    }

    fn admit(&self, data: &J::Value, kind: &J::Value, plan: J::Value) -> JsResult<J> {
        let js = self.js;
        let target = js.get(data, "target")?;
        match js.text(kind).as_deref() {
            Some("budget") => self.helper("recordTeamTimeline", &[self.option("team")?, plan]),
            Some("admit") => {
                let runtime = self.host("worker", &[target])?;
                if !js.truthy(&runtime) || js.truthy(&js.get(&runtime, "closing")?) {
                    return Ok(js.null());
                }
                js.set(data, "runtime", &runtime)?;
                self.host("admit", std::slice::from_ref(&runtime))?;
                self.helper(
                    "messageContent",
                    &[
                        js.get(data, "message")?,
                        js.get(&self.option("team")?, "messageByteLimit")?,
                    ],
                )?;
                js.record(&[
                    ("owns", js.get(&runtime, "inputOwnsSettlement")?),
                    ("status", js.get(&runtime, "status")?),
                ])
            }
            Some("redirect") => self.redirect(data, &plan, target),
            Some("start") => self.start(data, plan),
            _ => Err(js.error("Error", "Unknown worker input admission effect")),
        }
    }

    fn redirect(&self, data: &J::Value, plan: &J::Value, target: J::Value) -> JsResult<J> {
        let js = self.js;
        let previous = self.map("get", &[js.get(plan, "previous")?])?;
        js.opt_call(&js.opt_get(&previous, "controller")?, "abort", &[])?;
        let runtime = js.get(data, "runtime")?;
        let reason = js.new_instance("Error", &[js.string("work redirected")])?;
        js.call(&js.get(&runtime, "controller")?, "abort", &[reason])?;
        if js.truthy(&js.get(plan, "held")?) {
            js.set(&runtime, "inputOwnsSettlement", &js.boolean(true))?;
            js.set(&runtime, "starting", &js.boolean(true))?;
            js.set(&runtime, "dependencies", &js.array(&[])?)?;
            js.opt_call(&runtime, "start", &[])?;
            js.set(&runtime, "start", &js.undefined())?;
            self.team("markPending", &[target, js.undefined()])?;
        }
        Ok(js.undefined())
    }
}
