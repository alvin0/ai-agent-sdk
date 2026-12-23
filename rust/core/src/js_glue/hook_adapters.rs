pub(super) mod lifecycle;
mod prompt;
pub(super) mod scope;
mod tool;
mod turn;

use super::{Js, JsResult, agent::overlay, callback::CallbackScope, promise::promise};

#[derive(Clone)]
struct Hooks<J: Js> {
    js: J,
    api: J::Value,
    scope: J::Value,
}

struct Effects<J: Js> {
    methods: J::Value,
    lifetime: CallbackScope<J>,
}

pub(super) fn factory<J: Js>(js: J, api: J::Value) -> JsResult<J> {
    let api = overlay(
        js,
        api,
        &[
            ("inspected", js.new_instance("WeakMap", &[])?),
            ("workerStops", js.new_instance("WeakSet", &[])?),
            ("continuedWorkers", js.new_instance("WeakSet", &[])?),
        ],
    )?;
    super::callback::callback_with(js, &api, dispatch)
}

fn dispatch<J: Js>(js: J, api: J::Value, args: &[J::Value]) -> JsResult<J> {
    let argument = |index| args.get(index).cloned().unwrap_or_else(|| js.undefined());
    let name = js.text(&argument(0)).unwrap_or_default();
    let first = argument(1);
    let hooks = Hooks {
        js,
        api,
        scope: first.clone(),
    };
    let second = || argument(2);
    let third = || argument(3);
    match name.as_str() {
        "append" => hooks.append(&first, second(), third()),
        "pending" => Ok(js.boolean(!hooks.pending(&first)?.is_empty())),
        "submit" => hooks.submit(second(), third()),
        "inspect" => hooks.inspect(second(), third()),
        "interceptor" => hooks.interceptor(second()),
        "turnHooks" => hooks.turn_hooks(second(), third(), argument(4)),
        "finishWorker" | "notify" => hooks.notify(name == "finishWorker", second()),
        _ => Err(js.error("TypeError", "Unknown lifecycle hook adapter operation")),
    }
}

impl<J: Js> Hooks<J> {
    fn api(&self, name: &str, args: &[J::Value]) -> JsResult<J> {
        self.js.call(&self.api, name, args)
    }

    fn scope(&self, name: &str, args: &[J::Value]) -> JsResult<J> {
        self.js.call(&self.scope, name, args)
    }

    fn fire(&self, event: &str, payload: J::Value, (signal, position): (J::Value, J::Value)) -> JsResult<J> {
        self.scope("fire", &[self.js.string(event), payload, signal, position])
    }

    fn assert_running(&self) -> JsResult<J> {
        self.scope("assertRunning", &[])
    }

    fn task(&self, name: &str, input: J::Value, effects: Effects<J>) -> JsResult<J> {
        let js = self.js;
        let Effects { methods, lifetime } = effects;
        let pending = self.api(
            "agentDefinitionTask",
            &[
                js.string(name),
                input,
                methods,
                js.record_static(&[("opaqueErrors", js.boolean(true))])?,
            ],
        );
        promise(js, |scope| async move {
            let result = scope.wait_result(pending).await;
            drop(lifetime);
            result
        })
    }

    fn stopped(&self, reason: J::Value) -> JsResult<J> {
        Err(self.js.throw(self.api("hookStopped", &[reason])?))
    }

    fn signal(&self, signal: J::Value) -> JsResult<J> {
        if self.js.is_undefined(&signal) {
            self.js.get_static(&self.scope, "signal")
        } else {
            Ok(signal)
        }
    }

    fn effects<T: Clone + 'static>(
        &self,
        state: T,
        names: &[&'static str],
        handle: impl Fn(&Self, T, &'static str, J::Value) -> JsResult<J> + Copy + 'static,
    ) -> JsResult<J, Effects<J>> {
        let js = self.js;
        let methods = js.object()?;
        let mut lifetime = CallbackScope::new(js);
        for &name in names {
            let hooks = self.clone();
            let state = state.clone();
            js.set(
                &methods,
                name,
                &lifetime.function(move |[value, _, _]| handle(&hooks, state.clone(), name, value))?,
            )?;
        }
        Ok(Effects { methods, lifetime })
    }

    fn policy(
        &self,
        name: &str,
        input: J::Value,
        effect: impl Fn(J::Value, J::Value) -> JsResult<J> + 'static,
    ) -> JsResult<J> {
        let mut lifetime = CallbackScope::new(self.js);
        let effect = lifetime.function(move |[kind, value, _]| effect(kind, value))?;
        self.api("agentPolicy", &[self.js.string(name), input, effect])
    }

    fn map(&self, name: &str, method: &str, args: &[J::Value]) -> JsResult<J> {
        self.js.call(&self.js.get(&self.api, name)?, method, args)
    }

    fn method(
        &self,
        state: &J::Value,
        invoke: impl Fn(Self, J::Value, [J::Value; 3]) -> JsResult<J> + 'static,
    ) -> JsResult<J> {
        let js = self.js;
        let data = js.record_static(&[
            ("api", self.api.clone()),
            ("scope", self.scope.clone()),
            ("state", state.clone()),
        ])?;
        let callback = super::callback::callback_with(js, &data, move |js, data, args| {
            let mut values = args.iter().cloned().chain(std::iter::repeat_with(|| js.undefined()));
            let args = std::array::from_fn(|_| values.next().unwrap_or_else(|| js.undefined()));
            invoke(
                Self {
                    js,
                    api: js.get_static(&data, "api")?,
                    scope: js.get_static(&data, "scope")?,
                },
                js.get_static(&data, "state")?,
                args,
            )
        })?;
        Ok(callback)
    }
}

fn is<J: Js>(js: J, value: &J::Value, name: &str, text: &str) -> JsResult<J, bool> {
    Ok(js.equal(&js.opt_get(value, name)?, &js.string(text)))
}

fn at<J: Js>(js: J, value: &J::Value, index: &J::Value) -> JsResult<J> {
    js.call_static(&js.global_value("Reflect")?, "get", &[value.clone(), index.clone()])
}

fn decision<J: Js>(js: J, output: &J::Value) -> JsResult<J> {
    if js.is_undefined(output) {
        return Ok(js.null());
    }
    js.record_static(&[
        ("decision", js.get_static(output, "decision")?),
        ("reason", js.get_static(output, "reason")?),
    ])
}

fn text<J: Js>(js: J, message: &J::Value) -> JsResult<J> {
    let blocks = js.get_static(message, "content")?;
    let mut parts = Vec::new();
    for block in js.elements(&blocks)? {
        if is(js, &block, "type", "text")? {
            parts.push(js.get_static(&block, "text")?);
        }
    }
    js.call_static(&js.array(&parts)?, "join", &[js.string("\n")])
}
