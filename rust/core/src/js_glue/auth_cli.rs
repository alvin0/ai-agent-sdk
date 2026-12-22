use super::{
    Js, JsResult,
    callback::callback_with,
    promise::{Scope, promise},
};
use std::slice::from_ref;

pub(super) fn dispatch<J: Js>(js: J, method: &str, args: &J::Value, hooks: J::Value) -> JsResult<J> {
    if method == "authNode" {
        return super::auth_node::dispatch(js, args, hooks);
    }
    let provider = js.get(args, "0")?;
    let second = js.get(args, "1")?;
    match method {
        "authCliMessage" => message(js, provider),
        "authCliProgress" => progress(js, provider, second, hooks),
        "authCliSignals" => with_signals(js, provider, second, hooks),
        _ => promise(
            js,
            |scope| async move { cli(js, &scope, [provider, second], hooks).await },
        ),
    }
}

fn message<J: Js>(js: J, error: J::Value) -> JsResult<J> {
    if js.is_instance(&error, &js.global_value("Error")?)? {
        js.get(&error, "message")
    } else {
        js.global_call("String", &[error])
    }
}

fn progress<J: Js>(js: J, provider: J::Value, no_open: J::Value, hooks: J::Value) -> JsResult<J> {
    let state = js.record(&[
        ("provider", provider),
        ("noOpen", no_open),
        ("last", js.number(0.0)),
        ("hooks", hooks),
    ])?;
    let result = js.object()?;
    for key in ["onBrowser", "onPrompt", "onPoll"] {
        let callback = callback_with(js, &state, move |js, state, args| {
            progress_effect(js, &state, key, args)
        })?;
        js.set(&result, key, &callback)?;
    }
    Ok(result)
}

fn progress_effect<J: Js>(js: J, state: &J::Value, key: &str, args: &[J::Value]) -> JsResult<J> {
    let provider = js.get(state, "provider")?;
    let hooks = js.get(state, "hooks")?;
    let first = args.first().cloned().unwrap_or_else(|| js.undefined());
    let second = args.get(1).cloned().unwrap_or_else(|| js.undefined());
    if key == "onPoll" {
        let input = js.record(&[
            ("provider", provider),
            ("elapsed", first),
            ("interval", second),
            ("last", js.get(state, "last")?),
        ])?;
        let next = js.call(&hooks, "policy", &[js.string("cli.poll"), input])?;
        if js.truthy(&next) {
            js.set(state, "last", &js.get(&next, "last")?)?;
            output(js, &hooks, "stdout", js.get(&next, "message")?)?;
        }
    } else {
        let browser = key == "onBrowser";
        let url = js.get(&first, if browser { "url" } else { "verificationUrl" })?;
        let input = js.record(&[("provider", provider), ("url", url.clone())])?;
        if browser {
            js.define(&input, "browser", &js.boolean(true))?;
        } else {
            js.define(&input, "code", &js.get(&first, "userCode")?)?;
            js.define(&input, "expires", &js.get(&first, "expiresInSeconds")?)?;
            js.define(&input, "warning", &second)?;
        }
        let prompt = js.call(&hooks, "policy", &[js.string("cli.prompt"), input])?;
        output(js, &hooks, "stdout", prompt)?;
        if !browser || !js.truthy(&js.get(state, "noOpen")?) {
            js.call(
                &hooks,
                "openBrowser",
                &[if browser {
                    url
                } else {
                    js.get(&first, "verificationUrl")?
                }],
            )?;
        }
    }
    Ok(js.undefined())
}

fn with_signals<J: Js>(js: J, provider: J::Value, action: J::Value, hooks: J::Value) -> JsResult<J> {
    promise(js, |scope| async move {
        let controller = js.new_instance("AbortController", &[])?;
        let process = js.get(&hooks, "process")?;
        let antigravity = js.equal(&provider, &js.string("antigravity"));
        let data = js.array(&[provider, hooks, controller.clone()])?;
        let cancel = callback_with(js, &data, move |js, data, _| cancel(js, &data, antigravity))?;
        js.call(&process, "once", &[js.string("SIGINT"), cancel.clone()])?;
        if antigravity {
            js.call(&process, "once", &[js.string("SIGTERM"), cancel.clone()])?;
        }
        let result = scope
            .wait_result(
                js.get(&controller, "signal")
                    .and_then(|signal| js.invoke(&action, &js.undefined(), &[signal])),
            )
            .await;
        js.call(&process, "off", &[js.string("SIGINT"), cancel.clone()])?;
        js.call(&process, "off", &[js.string("SIGTERM"), cancel])?;
        result
    })
}

fn cancel<J: Js>(js: J, data: &J::Value, antigravity: bool) -> JsResult<J> {
    let provider = js.get(data, "0")?;
    let hooks = js.get(data, "1")?;
    let controller = js.get(data, "2")?;
    if antigravity {
        let error = js.construct(
            &js.get(&hooks, "AgentSdkError")?,
            &[js.string("Antigravity sign-in cancelled"), js.string("ABORTED")],
        )?;
        js.call(&controller, "abort", &[error])?;
    } else {
        js.call(&controller, "abort", &[])?;
        let text = if js.equal(&provider, &js.string("codex")) {
            "\ncodex: login cancelled\n"
        } else {
            "\ncopilot: cancelled\n"
        };
        output(js, &hooks, "stdout", js.string(text))?;
    }
    Ok(js.undefined())
}

async fn cli<J: Js>(js: J, scope: &Scope<J>, [provider, effects]: [J::Value; 2], hooks: J::Value) -> JsResult<J> {
    let process = js.get(&hooks, "process")?;
    let args = js.call(&js.get(&process, "argv")?, "slice", &[js.number(2.0)])?;
    let result = cli_run(js, scope, [&provider, &hooks, &args], effects).await;
    let code = match result {
        Ok(code) => code,
        Err(error) => {
            let error = js.caught(error)?;
            let antigravity = js.equal(&provider, &js.string("antigravity"));
            let usage = js.call(&args, "includes", &[js.string("--usage")])?;
            let message = if antigravity && !js.is_instance(&error, &js.global_value("Error")?)? {
                js.string("Antigravity sign-in failed")
            } else {
                message(js, error)?
            };
            let input = js.record(&[("provider", provider), ("usage", usage), ("message", message)])?;
            let text = js.call(&hooks, "policy", &[js.string("cli.failure"), input])?;
            output(js, &hooks, if antigravity { "stderr" } else { "stdout" }, text)?;
            js.number(1.0)
        }
    };
    js.set(&process, "exitCode", &code)?;
    Ok(js.undefined())
}

async fn cli_run<J: Js>(
    js: J,
    scope: &Scope<J>,
    [provider, hooks, args]: [&J::Value; 3],
    effects: J::Value,
) -> JsResult<J> {
    let input = js.record(&[("provider", provider.clone()), ("args", args.clone())])?;
    let flags = js.call(hooks, "policy", &[js.string("cli.flags"), input])?;
    let state = js.record(&[
        ("provider", provider.clone()),
        ("effects", effects),
        ("hooks", hooks.clone()),
        ("flags", flags),
    ])?;
    let run = callback_with(js, &state, |js, state, args| {
        let signal = args.first().cloned().unwrap_or_else(|| js.undefined());
        cli_task(js, &state, signal)
    })?;
    let result = if js.equal(provider, &js.string("codex")) {
        let signal = js.get(&js.new_instance("AbortController", &[])?, "signal")?;
        js.invoke(&run, &js.undefined(), &[signal])
    } else {
        with_signals(js, provider.clone(), run, hooks.clone())
    };
    scope.wait_result(result).await
}

fn cli_task<J: Js>(js: J, state: &J::Value, signal: J::Value) -> JsResult<J> {
    let flags = js.get(state, "flags")?;
    let effects = js.get(state, "effects")?;
    let pairs = js.invoke(&effects, &js.undefined(), &[flags.clone(), signal])?;
    let callbacks = js.new_instance("Map", &[])?;
    for pair in js.elements(&pairs)? {
        let key = js.call(&js.string("node.cli."), "concat", &[js.get(&pair, "0")?])?;
        js.call(&callbacks, "set", &[key, js.get(&pair, "1")?])?;
    }
    let hooks = js.get(state, "hooks")?;
    let print = callback_with(js, &hooks, |js, hooks, args| {
        output(
            js,
            &hooks,
            "stdout",
            args.first().cloned().unwrap_or_else(|| js.undefined()),
        )?;
        Ok(js.undefined())
    })?;
    js.call(&callbacks, "set", &[js.string("node.cli.print"), print])?;
    let input = js.record(&[("provider", js.get(state, "provider")?), ("flags", flags)])?;
    js.call(&hooks, "task", &[js.string("cli.run"), input, callbacks])
}

fn output<J: Js>(js: J, hooks: &J::Value, stream: &str, message: J::Value) -> JsResult<J> {
    let process = js.get(hooks, "process")?;
    js.call(&js.get(&process, stream)?, "write", from_ref(&message))
}
