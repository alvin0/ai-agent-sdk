mod project;

use super::{Js, JsResult, Round, Scope, overlay, promise};

type Effect<J> = fn(Effects<J>) -> JsResult<J>;

impl<J: Js> Round<J> {
    pub(super) fn effects(&self, context: J::Value, record: J::Value) -> JsResult<J> {
        let js = self.js;
        let state = js.record(&[("context", context), ("record", record)])?;
        let effect = js.record(&[
            ("stopped", self.bind(&state, Effects::stopped)?),
            ("beforeStep", self.bind(&state, Effects::before_step)?),
            ("rejected", self.bind(&state, Effects::rejected)?),
            ("project", self.bind(&state, Effects::project)?),
            ("checkpoint", self.bind(&state, Effects::checkpoint)?),
            ("releaseBoundary", self.bind(&state, Effects::release_boundary)?),
            ("startRound", self.bind(&state, Effects::start_round)?),
        ])?;
        let getter = js.record(&[
            ("get", self.bind(&state, Effects::request)?),
            ("enumerable", js.boolean(true)),
            ("configurable", js.boolean(true)),
        ])?;
        js.call(
            &js.global_value("Object")?,
            "defineProperty",
            &[effect, js.string("request"), getter],
        )
    }

    fn bind(&self, state: &J::Value, f: Effect<J>) -> JsResult<J> {
        let js = self.js;
        let hooks = self.hooks.clone();
        let callback = js.function(move |[state, _, _]| {
            f(Effects {
                round: Self {
                    js,
                    hooks: hooks.clone(),
                },
                state,
            })
        })?;
        js.bind_private(&callback, &[js.undefined(), state.clone()])
    }
}

struct Effects<J: Js> {
    round: Round<J>,
    state: J::Value,
}

impl<J: Js> Effects<J> {
    fn context(&self) -> JsResult<J> {
        self.round.js.get(&self.state, "context")
    }

    fn request(self) -> JsResult<J> {
        let js = self.round.js;
        js.get(&js.get(&self.state, "projection")?, "request")
    }

    fn record(&self, result: J::Value) -> JsResult<J> {
        let js = self.round.js;
        js.invoke(&js.get(&self.state, "record")?, &js.undefined(), &[result])
    }

    fn stopped(self) -> JsResult<J> {
        let js = self.round.js;
        let context = self.context()?;
        let options = js.get(&context, "options")?;
        let signal = js.get(&context, "signal")?;
        let stop = self
            .round
            .hook("accountingUsageStop", &[js.get(&options, "accounting")?])?;
        if js.is_undefined(&stop) && !self.round.aborted(&signal)? {
            return Ok(js.boolean(false));
        }
        let finish = if self.round.aborted(&signal)? {
            let message = self.round.hook("messageOf", &[js.get(&signal, "reason")?])?;
            self.finish("aborted", "ABORTED", message)?
        } else {
            js.record(&[("kind", js.string("stop"))])?
        };
        let result = self.result(&context, finish)?;
        if self.round.tagged(&stop, "kind", "error")? {
            js.set(&result, "usageRequired", &js.boolean(true))?;
        }
        if self.round.tagged(&stop, "kind", "usage-unavailable")? {
            js.set(&result, "usageUnavailable", &js.boolean(true))?;
        }
        self.record(result)?;
        Ok(js.boolean(true))
    }

    fn result(&self, context: &J::Value, finish: J::Value) -> JsResult<J> {
        let js = self.round.js;
        let ids = js.get(context, "afterToolCallIds")?;
        let timing = self.round.hook(
            "contentTiming",
            &[js.boolean(false), js.boolean(js.truthy(&js.get(&ids, "length")?))],
        )?;
        js.record(&[
            ("trace", js.get(context, "trace")?),
            ("finish", finish),
            ("calls", js.array(&[])?),
            ("afterToolCallIds", ids),
            ("timing", timing),
        ])
    }

    fn finish(&self, kind: &str, code: &str, message: J::Value) -> JsResult<J> {
        let js = self.round.js;
        let failure = js.record(&[("message", message), ("code", js.string(code))])?;
        js.record(&[("kind", js.string(kind)), ("failure", failure)])
    }

    fn rejected(self) -> JsResult<J> {
        let js = self.round.js;
        let reason = js.get(&js.get(&self.state, "decision")?, "reason")?;
        let context = self.context()?;
        self.record(self.result(&context, self.finish("error", "STEP_REJECTED", reason)?)?)
    }

    fn release_boundary(self) -> JsResult<J> {
        self.round.boundary(&self.context()?, false)
    }

    fn before_step(self) -> JsResult<J> {
        let js = self.round.js;
        promise(js, |scope| async move {
            let context = self.context()?;
            let options = js.get(&context, "options")?;
            let hook = js.opt_get(&js.get(&options, "hooks")?, "beforeStep")?;
            let history = self.round.history(&context)?;
            if js.is_undefined(&hook) {
                js.call(&history, "snapshot", &[])?;
                return Ok(js.boolean(false));
            }
            let invoke = self.step_hook(&context, hook)?;
            let signal = js.get(&context, "signal")?;
            let incoming = self.run_optional(invoke, [signal, options], "beforeStep")?;
            let decision = scope.wait_result(Ok(incoming)).await?;
            js.set(&self.state, "decision", &decision)?;
            Ok(js.boolean(self.round.tagged(&decision, "kind", "reject")?))
        })
    }

    fn step_hook(&self, context: &J::Value, hook: J::Value) -> JsResult<J> {
        let js = self.round.js;
        let hooks = self.round.hooks.clone();
        let callback = js.function(move |[context, hook, args]| {
            let round = Round {
                js,
                hooks: hooks.clone(),
            };
            let input = round.before_step_input(&context, &args)?;
            js.invoke(&hook, &js.undefined(), &[input])
        })?;
        js.bind_private(&callback, &[js.undefined(), context.clone(), hook])
    }

    fn run_optional(&self, hook: J::Value, [signal, options]: [J::Value; 2], name: &str) -> JsResult<J> {
        let js = self.round.js;
        let args = js.array(&[js.record(&[("signal", signal.clone())])?])?;
        let timing = js.record(&[("signal", signal), ("name", js.string(name))])?;
        self.round.hook("runOptionalHook", &[hook, args, options, timing])
    }

    fn checkpoint(self) -> JsResult<J> {
        let js = self.round.js;
        promise(js, |scope| async move {
            let context = self.context()?;
            let request = js.get(&js.get(&self.state, "projection")?, "request")?;
            let signal = js.get(&context, "signal")?;
            let request = overlay(js, request, &[("signal", signal.clone())])?;
            self.round.boundary(&context, true)?;
            let operation = self.checkpoint_call(&context, request, signal);
            if let Err(error) = scope.wait_result(operation).await {
                self.round.boundary(&context, false)?;
                let reason = self.round.hook("messageOf", &[js.caught(error)?])?;
                let message = self.round.string_prefix("history checkpoint failed: ", reason)?;
                let finish = self.finish("error", "CHECKPOINT_FAILED", message)?;
                self.record(self.result(&context, finish)?)?;
                return Ok(js.boolean(true));
            }
            Ok(js.boolean(false))
        })
    }

    fn checkpoint_call(&self, context: &J::Value, request: J::Value, signal: J::Value) -> JsResult<J> {
        let js = self.round.js;
        let options = js.get(context, "options")?;
        let hook = js.opt_get(&js.get(&options, "hooks")?, "checkpoint")?;
        let input = js.record(&[
            ("kind", js.string("before-model-request")),
            ("request", request),
            ("snapshot", js.call(&self.round.history(context)?, "snapshot", &[])?),
            ("signal", signal.clone()),
        ])?;
        self.round.if_present(&input, "logger", js.get(&options, "logger")?)?;
        let config = js.record(&[("signal", signal), ("name", js.string("checkpoint"))])?;
        self.round
            .hook("runOptionalHook", &[hook, js.array(&[input])?, options, config])
    }

    fn start_round(self) -> JsResult<J> {
        let js = self.round.js;
        promise(js, |scope| async move {
            let context = self.context()?;
            let projection = js.get(&self.state, "projection")?;
            let retention = js.get(&projection, "imageRetention")?;
            self.round
                .emit_start(
                    &scope,
                    [context.clone(), js.get(&projection, "request")?, retention.clone()],
                )
                .await?;
            if !js.is_undefined(&retention) {
                js.call(&self.round.history(&context)?, "recordImageRetention", &[retention])?;
            }
            Ok(js.undefined())
        })
    }
}

impl<J: Js> Round<J> {
    fn before_step_input(&self, context: &J::Value, args: &J::Value) -> JsResult<J> {
        let js = self.js;
        let position = js.get(context, "position")?;
        let input = js.record(&[
            ("turn", js.get(context, "turn")?),
            ("step", js.get(context, "step")?),
            ("workStep", js.get(&position, "workStep")?),
            ("phase", js.get(context, "phase")?),
        ])?;
        if js.truthy(&js.get(&position, "finalizing")?) {
            js.define(&input, "finalizing", &js.boolean(true))?;
        }
        js.define(&input, "messages", &self.live_messages(context)?)?;
        js.define(&input, "snapshot", &js.call(&self.history(context)?, "snapshot", &[])?)?;
        js.define(&input, "signal", &js.get(args, "signal")?)?;
        self.if_present(&input, "logger", js.get(&js.get(context, "options")?, "logger")?)?;
        js.define(&input, "emit", &js.get(context, "emitMaintenance")?)?;
        Ok(input)
    }
}
