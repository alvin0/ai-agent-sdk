//! Keep server selection and completion on the same captured configuration.
use super::*;

pub(super) fn setup<J: Js>(js: J, [host, _, _]: [J::Value; 3]) -> JsResult<J> {
    let config = js.get_static(&host, "config")?;
    let catalog = js.get_static(&config, "catalog")?;
    let facts = server::facts(js, [config, js.get_static(&host, "ToolRegistry")?, js.undefined()])?;
    let effect = js.call_static(&host, "send", &[facts])?;
    let [turn, step] = js.read_slots(&effect, ["turn", "step"])?;
    js.write_slot(&host, "catalog", &catalog)?;
    js.write_slot(&host, "effect", &effect)?;
    js.record_static(&[("turn", turn), ("step", step)])
}

fn expire<J: Js>(js: J, [state, _, _]: [J::Value; 3]) -> JsResult<J> {
    let [timer, plan] = js.read_slots(&state, ["timer", "plan"])?;
    let method = js.get_static(&timer, "abort")?;
    let constructor = live(js, "DOMException")?;
    let reason = js.construct(&constructor, &js.read_slots(&plan, ["reason", "name"])?)?;
    js.invoke(&method, &timer, &[reason])
}

pub(super) fn open<J: Js>(js: J, [state, _, _]: [J::Value; 3]) -> JsResult<J> {
    let [host, call, signal] = js.read_slots(&state, ["host", "call", "signal"])?;
    let get = |key| js.get_static(&host, key);
    let effect = get("effect")?;
    if matches(js, &effect, "kind", "pipeline")? {
        return Ok(js.undefined());
    }
    let plan = js.get_static(&effect, "plan")?;
    let hooks = js.record_static(&[
        ("signal", signal.clone()),
        ("pipelineFields", js.get_static(&plan, "pipelineFields")?),
        ("ToolRegistry", get("ToolRegistry")?),
        ("captured", get("captured")?),
        ("materializeToolArgument", get("materializeToolArgument")?),
    ])?;
    let candidate = server::select(js, [get("catalog")?, call, hooks])?;
    if matches(js, &candidate, "kind", "pipeline")? {
        return Ok(js.undefined());
    }
    let timer = js.new_instance("AbortController", &[])?;
    let scope = js.call_static(&host, "runAbortScope", &[timer.clone(), signal])?;
    js.write_slot(&state, "candidate", &candidate)?;
    js.write_slot(&state, "timer", &timer)?;
    js.write_slot(&state, "scope", &scope)?;
    js.write_slot(&state, "plan", &plan)?;
    let timeout = js.get_static(&plan, "timeout")?;
    let deadline = if js.equal(&timeout, &js.null()) {
        js.undefined()
    } else {
        let set = live(js, "setTimeout")?;
        let expire = bind_shared(js, "single-expire", &state, expire)?;
        js.invoke(&set, &js.undefined(), &[expire, js.get_static(&plan, "timeout")?])?
    };
    if js.type_of(&deadline) == Type::Object {
        js.opt_call(&deadline, "unref", &[])?;
    }
    js.record_static(&[
        ("scope", scope),
        ("deadline", deadline),
        ("teardown", js.get_static(&plan, "teardown")?),
    ])
}

pub(super) fn execute<J: Js>(js: J, [state, _, _]: [J::Value; 3]) -> JsResult<J> {
    let [host, call, candidate, position, scope] =
        js.read_slots(&state, ["host", "call", "candidate", "position", "scope"])?;
    let [tool, args] = js.read_slots(&candidate, ["tool", "args"])?;
    let prepared = js.record_static(&[("call", call), ("tool", tool), ("args", args)])?;
    let [turn, step] = js.read_slots(&position, ["turn", "step"])?;
    let frame = [
        turn,
        step,
        js.get_static(&scope, "signal")?,
        js.undefined(),
        position,
        js.string("caller"),
    ];
    body::run(
        js,
        prepare::Prepared::Object(prepared),
        js.get_static(&host, "executionHost")?,
        frame,
    )
}

pub(super) fn finish<J: Js>(js: J, [state, completion, _]: [J::Value; 3]) -> JsResult<J> {
    let [host, plan, timer, signal, scope] = js.read_slots(&state, ["host", "plan", "timer", "signal", "scope"])?;
    let reply = if js.truthy(&completion) && js.has(&completion, "reply")? {
        js.get_static(&completion, "reply")?
    } else {
        js.undefined()
    };
    let packet = js.record_static(&[
        ("kind", js.string("finish")),
        ("timeout", js.get_static(&plan, "timeout")?),
        ("teardown", js.get_static(&plan, "teardown")?),
        ("expired", js.get_static(&js.get_static(&timer, "signal")?, "aborted")?),
        ("cancelled", js.get_static(&signal, "aborted")?),
        ("settled", js.boolean(!js.is_undefined(&completion))),
        (
            "contextLength",
            js.opt_get_static(&js.opt_get_static(&reply, "additionalContext")?, "length")?,
        ),
        (
            "outcome",
            server::describe(
                js,
                [
                    reply.clone(),
                    js.get_static(&plan, "indent")?,
                    js.get_static(&host, "stringify")?,
                ],
            )?,
        ),
    ])?;
    let decision = js.call_static(&host, "send", &[packet])?;
    let get = |key| js.get_static(&decision, key);
    match js.text(&get("kind")?).as_deref() {
        Some("throw") => Err(js.throw(server::exception(js, [completion, js.undefined(), js.undefined()])?)),
        Some("fatal") => {
            let class = js.get_static(&host, "ToolError")?;
            let fatal = js.get_static(&class, "fatal")?;
            let message = get("message")?;
            let code = get("code")?;
            let cause = js.get_static(&js.get_static(&scope, "signal")?, "reason")?;
            Err(js.throw(js.invoke(&fatal, &class, &[message, code, js.record_static(&[("cause", cause)])?])?))
        }
        Some("return") => {
            let result = js.object()?;
            js.spread(&result, get("result")?)?;
            for (flag, key) in [("attach", "value"), ("context", "additionalContext")] {
                if js.truthy(&get(flag)?) {
                    js.write_slot(&result, key, &js.get_static(&reply, key)?)?;
                }
            }
            Ok(result)
        }
        _ => Ok(js.undefined()),
    }
}
