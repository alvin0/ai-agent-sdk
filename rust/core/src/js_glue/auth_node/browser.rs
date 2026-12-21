//! Browser (authorization-code + PKCE) logins over the loopback listener: the policy bounds the
//! port and wait, the provider package builds the authorization and completes the login.

use super::super::{
    Js, JsResult,
    callback::callback_with,
    promise::{Scope, promise},
};
use super::{arg, hook};

/// `runBrowserLogin(store, options, progress)` for Codex.
pub(super) fn codex<J: Js>(js: J, hooks: &J::Value, [store, options, progress]: [J::Value; 3]) -> JsResult<J> {
    let hooks = hooks.clone();
    promise(js, move |scope| async move {
        throw_if_aborted(js, &options)?;
        let state = js.record(&[
            ("hooks", hooks),
            ("store", store),
            ("options", options.clone()),
            ("progress", progress),
        ])?;
        let timeout = policy(js, &state, "timeout", ("timeoutMs", js.get(&options, "timeoutMs")?))?;
        js.set(&state, "timeout", &timeout)?;
        let wait = callback_with(js, &state, |js, state, _| js.get(&state, "timeout"))?;
        let authorize = callback_with(js, &state, |js, state, args| {
            let input = js.object()?;
            js.spread(&input, js.get(&state, "options")?)?;
            js.set(&input, "redirectUri", &arg(js, args, 0))?;
            hook(js, &state, "createBrowserAuthorization", &[input])
        })?;
        let complete = callback_with(js, &state, |js, state, args| {
            let input = js.object()?;
            js.spread(&input, js.get(&state, "options")?)?;
            js.set(&input, "signal", &arg(js, args, 2))?;
            let store = js.get(&state, "store")?;
            hook(
                js,
                &state,
                "completeBrowserLogin",
                &[store, arg(js, args, 0), arg(js, args, 1), input],
            )
        })?;
        loopback(js, &scope, &state, [wait, authorize, complete]).await
    })
}

/// `runAntigravityBrowserLogin(store, options, progress)`: the expected revision is read first.
pub(super) fn antigravity<J: Js>(js: J, hooks: &J::Value, [store, options, progress]: [J::Value; 3]) -> JsResult<J> {
    let hooks = hooks.clone();
    promise(js, move |scope| async move {
        throw_if_aborted(js, &options)?;
        let state = js.record(&[
            ("hooks", hooks),
            ("store", store),
            ("options", options.clone()),
            ("progress", progress),
        ])?;
        js.set(
            &state,
            "resolved",
            &hook(
                js,
                &state,
                "withAntigravityOAuthEnvironment",
                std::slice::from_ref(&options),
            )?,
        )?;
        let timeout = policy(js, &state, "timeout", ("timeoutMs", js.get(&options, "timeoutMs")?))?;
        let deadline = now(js)? + js.numeric(&timeout).unwrap_or(f64::NAN);
        js.set(&state, "deadline", &js.number(deadline))?;
        let revision = login_revision(js, &scope, &state, timeout).await?;
        js.set(&state, "expectedRevision", &revision)?;
        let wait = callback_with(js, &state, |js, state, _| {
            let deadline = js.numeric(&js.get(&state, "deadline")?).unwrap_or(f64::NAN);
            js.call(
                &js.global_value("Math")?,
                "max",
                &[js.number(1.0), js.number(deadline - now(js)?)],
            )
        })?;
        let authorize = callback_with(js, &state, |js, state, args| {
            let input = js.object()?;
            js.spread(&input, js.get(&state, "resolved")?)?;
            js.set(&input, "redirectUri", &arg(js, args, 0))?;
            hook(js, &state, "createAntigravityAuthorization", &[input])
        })?;
        let complete = callback_with(js, &state, |js, state, args| {
            let input = js.object()?;
            js.spread(&input, js.get(&state, "resolved")?)?;
            js.set(&input, "expectedRevision", &js.get(&state, "expectedRevision")?)?;
            js.set(&input, "signal", &arg(js, args, 2))?;
            let store = js.get(&state, "store")?;
            hook(
                js,
                &state,
                "completeAntigravityLogin",
                &[store, arg(js, args, 0), arg(js, args, 1), input],
            )
        })?;
        loopback(js, &scope, &state, [wait, authorize, complete]).await
    })
}

fn now<J: Js>(js: J) -> JsResult<J, f64> {
    Ok(js
        .numeric(&js.call(&js.global_value("Date")?, "now", &[])?)
        .unwrap_or(f64::NAN))
}

fn throw_if_aborted<J: Js>(js: J, options: &J::Value) -> JsResult<J, ()> {
    let signal = js.get(options, "signal")?;
    if !js.nullish(&signal) {
        js.call(&signal, "throwIfAborted", &[])?;
    }
    Ok(())
}

/// `browserPolicy(operation, provider, { [key]: browserNumber(value) })`.
fn policy<J: Js>(js: J, state: &J::Value, operation: &str, (key, value): (&str, J::Value)) -> JsResult<J> {
    let number = hook(js, state, "browserNumber", &[value])?;
    let provider = js.get(&js.get(state, "hooks")?, "provider")?;
    hook(
        js,
        state,
        "browserPolicy",
        &[js.string(operation), provider, js.record(&[(key, number)])?],
    )
}

async fn loopback<J: Js>(
    js: J,
    scope: &Scope<J>,
    state: &J::Value,
    [wait, authorize, complete]: [J::Value; 3],
) -> JsResult<J> {
    let options = js.get(state, "options")?;
    let provider = js.get(&js.get(state, "hooks")?, "provider")?;
    let prompt = callback_with(js, state, |js, state, args| {
        js.opt_call(&js.get(&state, "progress")?, "onPrompt", &[arg(js, args, 0)])
    })?;
    let input = js.record(&[
        ("provider", provider),
        ("callbackPath", js.get(&js.get(state, "hooks")?, "callbackPath")?),
        ("port", policy(js, state, "port", ("port", js.get(&options, "port")?))?),
        ("waitMs", wait),
        ("signal", js.get(&options, "signal")?),
        ("prompt", prompt),
        ("authorize", authorize),
        ("complete", complete),
    ])?;
    scope.wait_result(hook(js, state, "loopback", &[input])).await
}

async fn login_revision<J: Js>(js: J, scope: &Scope<J>, state: &J::Value, timeout: J::Value) -> JsResult<J> {
    let options = js.get(state, "options")?;
    let expected = js.get(&options, "expectedRevision")?;
    if !js.is_undefined(&expected) {
        return Ok(expected);
    }
    let abort_signal = js.global_value("AbortSignal")?;
    let deadline = js.call(&abort_signal, "timeout", &[timeout])?;
    let caller = js.get(&options, "signal")?;
    let signal = if js.truthy(&caller) {
        js.call(&abort_signal, "any", &[js.array(&[caller, deadline.clone()])?])?
    } else {
        deadline.clone()
    };
    let reading = hook(
        js,
        state,
        "readAntigravityCredentialRevision",
        &[js.get(state, "store")?, signal],
    );
    match scope.wait_result(reading).await {
        Ok(revision) => Ok(revision),
        Err(error) if js.truthy(&js.get(&deadline, "aborted")?) => {
            let _ = js.caught(error)?;
            let message = js.string("browser login timed out reading credentials");
            let failure = js.construct(
                &js.get(&js.get(state, "hooks")?, "AgentSdkError")?,
                &[message, js.string("ANTIGRAVITY_AUTH_TIMEOUT")],
            )?;
            Err(js.throw(failure))
        }
        Err(error) => Err(error),
    }
}
