use super::{Js, JsResult, Observation, Rc, TeamSurface, bind_callback, overlay};
use crate::js_glue::promise::promise;

impl<J: Js> Observation<J> {
    pub(super) fn options(&self, member: J::Value, options: J::Value) -> JsResult<J> {
        let js = self.js;
        let port = js.get(&options, "observation")?;
        let port = if js.nullish(&port) {
            js.get(&self.get("hooks")?, "NOOP_OBSERVATION_PORT")?
        } else {
            port
        };
        let result = overlay(js, options.clone(), &[])?;
        let data = js.record(&[
            ("state", self.state.clone()),
            ("options", options.clone()),
            ("port", port.clone()),
            ("member", member),
        ])?;
        let observation = js.record(&[("mode", js.get(&port, "mode")?)])?;
        for method in ["openSpan", "capture", "checkpoint"] {
            if method == "checkpoint" && js.is_undefined(&js.get(&port, method)?) {
                continue;
            }
            let surface = Rc::clone(&self.surface);
            let callback = bind_callback(js, &data, move |[data, input, signal]| {
                invoke(js, (&data, &surface), method, [input, signal])
            })?;
            js.define(&observation, method, &callback)?;
        }
        js.set(&result, "observation", &observation)?;
        let hooks = overlay(js, js.get(&options, "hooks")?, &[])?;
        for method in ["checkpoint", "onTurnEnd"] {
            let surface = Rc::clone(&self.surface);
            let callback = bind_callback(js, &data, move |[data, context, _]| {
                hook(js, (data, Rc::clone(&surface)), method, context)
            })?;
            js.set(&hooks, method, &callback)?;
        }
        js.set(&result, "hooks", &hooks)?;
        Ok(result)
    }

    fn activity(&self, member: J::Value, context: &J::Value) -> JsResult<J> {
        let js = self.js;
        if js.equal(&js.get(context, "kind")?, &js.string("before-tool-dispatch")) {
            let call = js.get(context, "call")?;
            self.hook(
                "progressActivity",
                &[
                    self.get("team")?,
                    js.record(&[
                        ("kind", js.string("tool")),
                        ("member", member),
                        ("name", js.get(&call, "toolName")?),
                        ("args", js.get(&call, "rawArguments")?),
                    ])?,
                ],
            )?;
        }
        Ok(js.undefined())
    }

    fn budget(&self, member: J::Value, context: &J::Value) -> JsResult<J> {
        let js = self.js;
        let reason = js.get(&js.get(context, "outcome")?, "reason")?;
        let kind = js.get(&reason, "kind")?;
        let projected = js.record(&[("kind", kind.clone())])?;
        if js.equal(&kind, &js.string("budget-exhausted")) {
            js.define(&projected, "budget", &js.get(&reason, "budget")?)?;
        }
        self.call(
            js.string("budget"),
            js.record(&[("member", member), ("reason", projected)])?,
            js.undefined(),
        )
    }
}

fn invoke<J: Js>(
    js: J,
    (data, surface): (&J::Value, &Rc<TeamSurface>),
    method: &str,
    [input, signal]: [J::Value; 2],
) -> JsResult<J> {
    let port = js.get(data, "port")?;
    if method != "openSpan" {
        let observation = Observation {
            js,
            state: js.get(data, "state")?,
            surface: Rc::clone(surface),
        };
        let projected = js.record(&[("member", js.get(data, "member")?), ("event", input.clone())])?;
        observation.call(js.string("observe"), projected, input.clone())?;
    }
    if method == "checkpoint" {
        js.call(&port, method, &[input, signal])
    } else {
        js.call(&port, method, &[input])
    }
}

fn hook<J: Js>(
    js: J,
    (data, surface): (J::Value, Rc<TeamSurface>),
    method: &'static str,
    context: J::Value,
) -> JsResult<J> {
    promise(js, |scope| async move {
        let observer = Observation {
            js,
            state: js.get(&data, "state")?,
            surface,
        };
        let member = js.get(&data, "member")?;
        if method == "checkpoint" {
            observer.activity(member, &context)?;
        } else {
            observer.budget(member, &context)?;
        }
        let original = js.get(&js.get(&data, "options")?, "hooks")?;
        scope.wait_result(js.opt_call(&original, method, &[context])).await
    })
}
