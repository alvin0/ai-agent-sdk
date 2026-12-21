use super::{Js, JsResult, integration};
pub(in crate::js_glue::mcp) enum Attempt<V> {
    Paired(V),
    Separate([V; 2]),
}

pub(in crate::js_glue::mcp) fn begin_attempt<J: Js>(
    js: J,
    hooks: &J::Value,
    facts: [J::Value; 3],
) -> JsResult<J, Attempt<J::Value>> {
    let host = integration(js, hooks)?;
    let [logger, family, operation] = facts;
    let args = [js.string("mcp-client"), logger, family, operation];
    if js.is_undefined(&host) {
        return super::local::begin(js, true, args).map(Attempt::Paired);
    }
    let method = js.get_static(&host, "beginPair")?;
    if !js.is_undefined(&method) {
        return js.invoke(&method, &host, &args).map(Attempt::Paired);
    }
    let operation = js.call_static(&host, "begin", &args)?;
    let attempt = js.call_static(&operation, "attempt", &[js.number(1.0)])?;
    Ok(Attempt::Separate([operation, attempt]))
}

pub(in crate::js_glue::mcp) fn settle<J: Js>(
    js: J,
    handles: &Attempt<J::Value>,
    method: &str,
    args: &[J::Value],
) -> JsResult<J, ()> {
    match handles {
        Attempt::Paired(finish) => {
            let code = args.first().cloned().unwrap_or_else(|| js.undefined());
            js.invoke(finish, &js.undefined(), &[js.string(method), code])?;
        }
        Attempt::Separate([operation, attempt]) => match method {
            "failAttempt" => {
                js.call(attempt, "fail", args)?;
            }
            "failOperation" => {
                js.call(operation, "fail", args)?;
            }
            _ => {
                js.call(attempt, method, args)?;
                js.call(operation, method, args)?;
            }
        },
    }
    Ok(())
}
