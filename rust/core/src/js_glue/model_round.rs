//! One bounded model request. Rust drives the round's effects in order; the
//! host streams the response and builds the round result through hooks.

use super::{
    Js, JsResult,
    callback::CallbackScope,
    promise::{Scope, promise},
};

const ROUND_TASK: &str = r#"{"operation":"round"}"#;
const EFFECTS: [&str; 7] = [
    "stopped",
    "beforeStep",
    "rejected",
    "project",
    "checkpoint",
    "releaseBoundary",
    "startRound",
];

#[derive(Clone)]
struct Round<J: Js> {
    js: J,
    hooks: J::Value,
    context: J::Value,
    effects: J::Value,
    state: J::Value,
}

pub(super) fn run<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let input = js.get_static(args, "0")?;
    let hooks = js.get_static(args, "1")?;
    promise(js, |scope| async move {
        let context = js.call(&hooks, "createRoundContext", &[input])?;
        let state = js.object()?;
        let record = {
            let state = state.clone();
            js.function(move |[result, _, _]| {
                js.set_static(&state, "result", &result)?;
                Ok(js.undefined())
            })?
        };
        let effects = js.call(&hooks, "requestEffects", &[context.clone(), record])?;
        Round {
            js,
            hooks,
            context,
            effects,
            state,
        }
        .drive(&scope)
        .await
    })
}

impl<J: Js> Round<J> {
    async fn drive(&self, scope: &Scope<J>) -> JsResult<J> {
        let js = self.js;
        let mut lifetime = CallbackScope::new(js);
        let callbacks = js.new_instance("Map", &[])?;
        for name in EFFECTS {
            js.call_static(&callbacks, "set", &[js.string(name), js.get(&self.effects, name)?])?;
        }
        for (name, store) in [("streamRound", "stream"), ("finishRound", "result")] {
            let round = self.clone();
            let callback = lifetime.function(move |_| round.step(store))?;
            js.call_static(&callbacks, "set", &[js.string(name), callback])?;
        }
        let runtime = js.call(&self.hooks, "requireRustRuntime", &[])?;
        let task = js.call(&runtime, "agentRoundTask", &[js.string(ROUND_TASK)])?;
        let host = js.call(
            &self.hooks,
            "createRustHost",
            &[js.record(&[("callbacks", callbacks)])?],
        )?;
        let options = js.record(&[("opaqueErrors", js.boolean(true))])?;
        scope
            .wait_result(js.call(&self.hooks, "runRustTask", &[task, host, options]))
            .await?;
        drop(lifetime);
        let result = js.get_static(&self.state, "result")?;
        if js.is_undefined(&result) {
            return Err(js.error("Error", "Rust model round did not publish a result"));
        }
        Ok(result)
    }

    /// Stream the response, or finish the round from the streamed response.
    fn step(&self, store: &'static str) -> JsResult<J> {
        let js = self.js;
        let round = self.clone();
        promise(js, move |scope| async move {
            let pending = if store == "stream" {
                let request = js.get_static(&round.effects, "request")?;
                js.call(&round.hooks, "streamModelRound", &[round.context.clone(), request])
            } else {
                let stream = js.get_static(&round.state, "stream")?;
                js.call(&round.hooks, "finishModelRound", &[round.context.clone(), stream])
            };
            let value = scope.wait_result(pending).await?;
            js.set_static(&round.state, store, &value)?;
            Ok(js.undefined())
        })
    }
}
