//! The Copilot token exchange a conformance run answers locally: exchange
//! requests get a scripted token, everything else goes to the scripted fetch.

use super::{Js, JsResult, Type, promise::promise};

/// One fetch through the wrapper: answer the exchange, or delegate to `inner`.
pub(super) fn exchange<J: Js>(js: J, args: &J::Value, hooks: J::Value) -> JsResult<J> {
    let inner = js.get_static(args, "0")?;
    let input = js.get_static(args, "1")?;
    let init = js.get_static(args, "2")?;
    promise(js, move |scope| async move {
        let runtime = js.call(&hooks, "requireRuntime", &[])?;
        let clock = js.function(move |_| js.call(&js.global_value("Date")?, "now", &[]))?;
        let url = request_url(js, &input)?;
        let answer = js.call(&runtime, "policy", &[js.string("testkit.copilotExchange"), url, clock])?;
        if js.type_of(&answer) != Type::Null {
            return token_response(js, &hooks, answer);
        }
        let state = js.object()?;
        let delegate = delegate(js, &state, [inner, input, init])?;
        scope
            .wait_result(js.call(&runtime, "effect", &[js.string("copilotFetch"), delegate]))
            .await?;
        js.get_static(&state, "result")
    })
}

/// The scripted exchange reply: the conformance token and its expiry.
fn token_response<J: Js>(js: J, hooks: &J::Value, answer: J::Value) -> JsResult<J> {
    let payload = js.record(&[
        ("token", js.get_static(hooks, "token")?),
        ("expires_at", js.get_static(&answer, "expiresAt")?),
    ])?;
    let body = js.call(&js.global_value("JSON")?, "stringify", &[payload])?;
    js.new_instance("Response", &[body, answer])
}

/// The effect callback: await the scripted fetch, keeping its response on `state`.
fn delegate<J: Js>(js: J, state: &J::Value, [inner, input, init]: [J::Value; 3]) -> JsResult<J> {
    let state = state.clone();
    js.function(move |_| {
        let (inner, input, init, state) = (inner.clone(), input.clone(), init.clone(), state.clone());
        promise(js, move |scope| async move {
            let response = js.invoke(&inner, &js.undefined(), &[input, init])?;
            let response = scope
                .wait_result(js.call(&js.global_value("Promise")?, "resolve", &[response]))
                .await?;
            js.set_static(&state, "result", &response)?;
            Ok(js.undefined())
        })
    })
}

/// The target URL from any of the three shapes `fetch` accepts.
fn request_url<J: Js>(js: J, input: &J::Value) -> JsResult<J> {
    if js.type_of(input) == Type::String {
        return Ok(input.clone());
    }
    let prototype = js.get_static(&js.global_value("URL")?, "prototype")?;
    if js.truthy(&js.call(&prototype, "isPrototypeOf", std::slice::from_ref(input))?) {
        return js.get_static(input, "href");
    }
    js.get_static(input, "url")
}
