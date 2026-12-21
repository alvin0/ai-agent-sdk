//! The default request-retry hook: Rust caps retries per turn and decides each delay from the
//! resolved policy and the failure; the host supplies the facts, the clock and the wait.

use super::super::super::{Js, JsResult, Type, callback::callback_with, promise::promise};
use super::{hook, policy as agent_policy};

/// `retryHost(options = {})`: resolves the policy and per-turn cap once, then decides per failure.
pub(super) fn host<J: Js>(js: J, hooks: &J::Value, options: J::Value) -> JsResult<J> {
    let options = if js.is_undefined(&options) {
        js.object()?
    } else {
        options
    };
    let supplied = js.get(&options, "policy")?;
    let policy = if !js.is_undefined(&supplied) && js.has(&supplied, "initialDelayMs")? {
        supplied
    } else {
        hook(
            js,
            hooks,
            "resolveRetryPolicy",
            &[supplied, js.string("requestRetryHook.policy")],
        )?
    };
    let per_turn = js.get(&options, "maxRetriesPerTurn")?;
    let cap = if js.nullish(&per_turn) {
        js.null()
    } else {
        let fact = hook(js, hooks, "numberFact", &[per_turn])?;
        if js.nullish(&fact) { js.string("invalid") } else { fact }
    };
    let data = js.record(&[("hooks", hooks.clone()), ("policy", policy.clone())])?;
    let effect = callback_with(js, &data, |js, data, args| {
        let policy = js.get(&data, "policy")?;
        match args.first() {
            Some(kind) if js.equal(kind, &js.string("mode")) => js.get(&policy, "mode"),
            _ => hook(
                js,
                &js.get(&data, "hooks")?,
                "numberFact",
                &[js.get(&policy, "maxRetries")?],
            ),
        }
    })?;
    let cap = agent_policy(js, hooks, ("loopRetryCap", cap), Some(effect))?;
    let random = js.get(&options, "random")?;
    let random = if js.nullish(&random) {
        js.get(&js.global_value("Math")?, "random")?
    } else {
        random
    };
    let wait = js.get(&options, "wait")?;
    let wait = if js.nullish(&wait) { js.undefined() } else { wait };
    let state = js.record(&[
        ("hooks", hooks.clone()),
        ("options", options),
        ("policy", policy),
        ("cap", cap),
        ("random", random),
        ("wait", wait),
    ])?;
    callback_with(js, &state, |js, state, args| {
        attempt(js, state, args.first().cloned().unwrap_or_else(|| js.undefined()))
    })
}

/// One failure: `'fail'` when Rust declines, otherwise the outcome of waiting out the delay.
fn attempt<J: Js>(js: J, state: J::Value, context: J::Value) -> JsResult<J> {
    promise(js, move |scope| async move {
        let failure = js.get(&context, "failure")?;
        let signal = js.get(&context, "signal")?;
        let facts = js.record(&[
            ("state", state.clone()),
            ("context", context),
            ("failure", failure),
            ("signal", signal.clone()),
        ])?;
        let effect = callback_with(js, &facts, |js, facts, args| {
            let arg = |index: usize| args.get(index).cloned().unwrap_or_else(|| js.undefined());
            fact(js, &facts, (&js.text(&arg(0)).unwrap_or_default(), arg(1)))
        })?;
        let hooks = js.get(&state, "hooks")?;
        let delay = agent_policy(js, &hooks, ("loopRetryDelay", js.get(&state, "cap")?), Some(effect))?;
        if js.type_of(&delay) == Type::Null {
            return Ok(js.string("fail"));
        }
        let wait = js.get(&state, "wait")?;
        let custom = !js.is_undefined(&wait);
        let input = js.record(&[("delay", delay), ("custom", js.boolean(custom))])?;
        let callbacks = wait_callbacks(js, wait, signal.clone())?;
        let signal = if custom {
            js.get(&js.new_instance("AbortController", &[])?, "signal")?
        } else {
            signal
        };
        let bridge = js.record(&[("unrefTimers", js.boolean(true)), ("opaqueErrors", js.boolean(true))])?;
        let args = [
            js.string("loopRetryWait"),
            input,
            callbacks,
            signal,
            js.boolean(true),
            bridge,
        ];
        scope.wait_result(hook(js, &hooks, "agentTask", &args)).await
    })
}

/// `{ wait: amount => wait(Number(amount), signal), aborted: () => signal.aborted }`.
fn wait_callbacks<J: Js>(js: J, wait: J::Value, signal: J::Value) -> JsResult<J> {
    let data = js.record(&[("wait", wait), ("signal", signal)])?;
    let wait = callback_with(js, &data, |js, data, args| {
        let amount = js.global_call("Number", &[args.first().cloned().unwrap_or_else(|| js.undefined())])?;
        js.invoke(
            &js.get(&data, "wait")?,
            &js.undefined(),
            &[amount, js.get(&data, "signal")?],
        )
    })?;
    let aborted = callback_with(js, &data, |js, data, _| js.get(&js.get(&data, "signal")?, "aborted"))?;
    js.record(&[("wait", wait), ("aborted", aborted)])
}

/// One fact the delay decision asks for.
fn fact<J: Js>(js: J, facts: &J::Value, (kind, value): (&str, J::Value)) -> JsResult<J> {
    let state = js.get(facts, "state")?;
    let hooks = js.get(&state, "hooks")?;
    let read = |target: &str, key: &str| js.get(&js.get(facts, target)?, key);
    let policy = |key: &str| js.get(&js.get(&state, "policy")?, key);
    let number = |value: J::Value| hook(js, &hooks, "numberFact", &[value]);
    match kind {
        "aborted" => read("signal", "aborted"),
        "failures" => number(read("context", "consecutiveFailures")?),
        "retries" => number(read("context", "retries")?),
        "code" => read("failure", "code"),
        "mode" => policy("mode"),
        "maxRetries" => number(policy("maxRetries")?),
        "matchesCode" => js.call(&policy("retryableCodes")?, "includes", &[value]),
        "requested" => number(read("failure", "providerRetryAfterMs")?),
        "initialDelay" => number(policy("initialDelayMs")?),
        "maxDelay" => number(policy("maxDelayMs")?),
        "jitter" => number(policy("jitterRatio")?),
        "random" => number(js.invoke(&js.get(&state, "random")?, &js.undefined(), &[])?),
        "exponent" => number(js.number(2_f64.powf(js.numeric(&value).unwrap_or(f64::NAN)))),
        "deadline" => number(deadline(js, &js.get(&state, "options")?)?),
        "now" => js.call(&js.global_value("Date")?, "now", &[]),
        _ => Err(js.error("TypeError", "Unknown request retry fact")),
    }
}

/// `typeof options.deadlineAt === 'function' ? options.deadlineAt() : options.deadlineAt`.
fn deadline<J: Js>(js: J, options: &J::Value) -> JsResult<J> {
    let deadline = js.get(options, "deadlineAt")?;
    if js.type_of(&deadline) == Type::Function {
        return js.call(options, "deadlineAt", &[]);
    }
    Ok(deadline)
}
