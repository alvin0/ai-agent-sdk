mod transaction;
use crate::run_engine::{CompactionTrigger, agent::CompactionDecision};

use super::{
    Js, JsResult,
    callback::{bind_callback, callback_with},
    promise::{Scope, promise, race_abort},
};

#[derive(Clone)]
struct Compactor<J: Js> {
    js: J,
    state: J::Value,
    api: J::Value,
}

pub(super) fn create<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let api = js.get(args, "2")?;
    let state = js.record(&[
        ("input", js.get(args, "0")?),
        ("owner", js.get(args, "1")?),
        ("policyState", js.call(&api, "createCompactionState", &[])?),
    ])?;
    let data = js.record(&[("state", state), ("api", api)])?;
    let output = js.object()?;
    for (method, trigger) in [
        ("beforeStep", CompactionTrigger::Pressure),
        ("onRequestError", CompactionTrigger::ContextOverflow),
        ("compactNow", CompactionTrigger::Manual),
    ] {
        let callback = callback_with(js, &data, move |js, data, args| {
            let host = Compactor {
                js,
                state: js.get(&data, "state")?,
                api: js.get(&data, "api")?,
            };
            host.method(trigger, args.first().cloned().unwrap_or_else(|| js.undefined()))
        })?;
        js.set(&output, method, &callback)?;
    }
    Ok(output)
}

impl<J: Js> Compactor<J> {
    fn method(&self, trigger: CompactionTrigger, value: J::Value) -> JsResult<J> {
        let js = self.js;
        if trigger == CompactionTrigger::Manual {
            let signal = if js.is_undefined(&value) {
                fresh_signal(js)?
            } else {
                value
            };
            return self.compact(js.string(trigger.kind()), signal, js.undefined());
        }
        let pressure = trigger == CompactionTrigger::Pressure;
        let code = if pressure {
            None
        } else {
            js.text(&js.get(&js.get(&value, "failure")?, "code")?)
        };
        let maintained = self.maintain(trigger.kind(), value, code.as_deref())?;
        let result = js.function(move |[value, _, _]| {
            Ok(if pressure || js.nullish(&value) {
                js.undefined()
            } else {
                value
            })
        })?;
        js.call(&maintained, "then", &[result])
    }

    fn input(&self) -> JsResult<J> {
        self.js.get(&self.state, "input")
    }

    fn policy(&self) -> JsResult<J> {
        self.js.get(&self.input()?, "policy")
    }

    fn api(&self, name: &str, args: &[J::Value]) -> JsResult<J> {
        self.js.call(&self.api, name, args)
    }

    fn task(&self, name: &str, input: J::Value, (effects, signal): (J::Value, J::Value)) -> JsResult<J> {
        self.api(
            "agentTask",
            &[self.js.string(name), input, effects, signal, self.js.boolean(true)],
        )
    }

    fn maintain(&self, trigger: &str, context: J::Value, code: Option<&str>) -> JsResult<J> {
        let js = self.js;
        let policy = self.policy()?;
        let input = js.record(&[
            ("trigger", js.string(trigger)),
            ("auto", js.get(&policy, "auto")?),
            ("contextOverflow", js.boolean(CompactionTrigger::context_overflow(code))),
            ("retries", js.get(&policy, "compactionRetries")?),
            ("overflowLimit", js.get(&policy, "maxOverflowRetries")?),
        ])?;
        let data = js.record(&[
            ("context", context.clone()),
            ("trigger", js.string(trigger)),
            ("state", self.state.clone()),
            ("api", self.api.clone()),
        ])?;
        let effects = js.object()?;
        for name in [
            "cooldown",
            "sameTurn",
            "resetTurn",
            "allowOverflow",
            "completeOverflow",
            "beginPressure",
            "backoff",
            "finishPressure",
            "failedPressure",
            "compact",
        ] {
            let effect = bind_callback(js, &data, move |[data, value, _]| {
                let host = Compactor {
                    js,
                    state: js.get_static(&data, "state")?,
                    api: js.get_static(&data, "api")?,
                };
                host.maintenance_effect(name, &data, value)
            })?;
            js.set(&effects, name, &effect)?;
        }
        self.task("compactorMaintain", input, (effects, js.get(&context, "signal")?))
    }

    fn maintenance_effect(&self, name: &str, data: &J::Value, value: J::Value) -> JsResult<J> {
        let js = self.js;
        let context = js.get(data, "context")?;
        let state = js.get(&self.state, "policyState")?;
        let (method, args) = match name {
            "cooldown" => ("consumePressureCooldown", vec![]),
            "sameTurn" => ("isOverflowTurn", vec![js.get(&context, "turn")?]),
            "resetTurn" => ("resetOverflowTurn", vec![js.get(&context, "turn")?]),
            "allowOverflow" => ("allowOverflow", vec![value]),
            "completeOverflow" => ("completeOverflow", vec![]),
            "beginPressure" => ("beginPressure", vec![]),
            "backoff" => ("setPressureBackoff", vec![value]),
            "finishPressure" => ("finishPressure", js.elements(&value)?),
            "failedPressure" => ("failPressure", vec![]),
            _ => {
                return self.compact(
                    js.get(data, "trigger")?,
                    js.get(&context, "signal")?,
                    js.get(&context, "emit")?,
                );
            }
        };
        js.call(&state, method, &args)
    }

    fn compact(&self, trigger: J::Value, caller: J::Value, emit: J::Value) -> JsResult<J> {
        let js = self.js;
        let host = self.clone();
        promise(js, |job| async move {
            if !CompactionDecision::idle(false, js.truthy(&js.get(&host.state, "active")?)) {
                return Ok(js.null());
            }
            let policy = host.policy()?;
            let timeout = js.get(&policy, "summaryTimeoutMs")?;
            let max = js.get(&policy, "maxToolResultChars")?;
            let deadline = if js.is_undefined(&timeout) {
                fresh_signal(js)?
            } else {
                js.call(&js.global_value("AbortSignal")?, "timeout", &[timeout])?
            };
            let signal = js.combine_abort_signals(&[caller.clone(), deadline.clone()])?;
            js.call(&signal, "throwIfAborted", &[])?;
            let state = js.record(&[
                ("signal", signal),
                ("caller", caller),
                ("deadline", deadline),
                ("emit", emit),
                ("maxToolResultChars", max),
                ("trigger", trigger),
            ])?;
            js.set(&host.state, "active", &js.boolean(true))?;
            let result = host.transact(&job, state).await;
            js.set(&host.state, "active", &js.boolean(false))?;
            result
        })
    }

    async fn budget(&self, job: &Scope<J>, total: J::Value, signal: &J::Value) -> JsResult<J> {
        let js = self.js;
        let input = self.input()?;
        let policy = js.get(&input, "policy")?;
        let registry = js.get(&input, "registry")?;
        let config = js.call(&input, "config", &[])?;
        let key = self.budget_key(&config)?;
        let mut budget = js.get(&self.state, "modelBudget")?;
        if !js.equal(&js.opt_get(&budget, "key")?, &key) {
            let Some(resolved) = self
                .resolve_model_budget(job, &registry, (&config, signal, &policy))
                .await?
            else {
                return Ok(js.null());
            };
            budget = js.record(&[("key", key), ("budget", resolved)])?;
            js.set(&self.state, "modelBudget", &budget)?;
        }
        self.api(
            "resolveCompactionBudget",
            &[policy, js.opt_get(&budget, "budget")?, total],
        )
    }

    async fn resolve_model_budget(
        &self,
        job: &Scope<J>,
        registry: &J::Value,
        (config, signal, policy): (&J::Value, &J::Value, &J::Value),
    ) -> JsResult<J, Option<J::Value>> {
        let js = self.js;
        match self.model_budget(job, registry, (config, signal)).await {
            Ok(value) => Ok(Some(value)),
            Err(error) => {
                js.caught(error)?;
                let limited = !js.is_undefined(&js.get(policy, "maxInputTokens")?);
                Ok(CompactionDecision::remember_budget(true, limited).then(|| js.null()))
            }
        }
    }

    fn budget_key(&self, config: &J::Value) -> JsResult<J> {
        let js = self.js;
        let provider = js.global_call("String", &[js.get(config, "provider")?])?;
        let model = js.get(config, "model")?;
        let tokens = js.get(config, "maxTokens")?;
        let reserve = (!js.nullish(&tokens))
            .then(|| js.global_call("String", &[tokens]))
            .transpose()?;
        let [provider, a, model, b, reserve] =
            CompactionDecision::budget_key(provider, model, reserve, |s| js.string(s));
        js.call(&provider, "concat", &[a, model, b, reserve])
    }

    async fn model_budget(
        &self,
        job: &Scope<J>,
        registry: &J::Value,
        (config, signal): (&J::Value, &J::Value),
    ) -> JsResult<J> {
        let js = self.js;
        let info = js.call(
            registry,
            "resolveModelInfo",
            &[js.get(config, "provider")?, js.get(config, "model")?, signal.clone()],
        )?;
        if js.truthy(&js.get(signal, "aborted")?) {
            js.call(&info, "catch", &[js.function(move |_| Ok(js.undefined()))?])?;
        }
        let result = job
            .wait_result(race_abort(js, &info, signal.clone(), "operation aborted"))
            .await?;
        self.api("modelCompactionBudget", &[config.clone(), result])
    }
}

fn fresh_signal<J: Js>(js: J) -> JsResult<J> {
    js.get(&js.new_instance("AbortController", &[])?, "signal")
}
