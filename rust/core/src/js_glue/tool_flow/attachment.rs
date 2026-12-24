//! One JS-owned state per attachment. Bound callbacks reference the state
//! through the engine so the entire graph can be collected after shutdown.
use super::*;
use crate::run_engine::program::Closed;

pub(in crate::js_glue) fn attach<J: Js>(js: J, [s, attachment, input]: [J::Value; 3]) -> JsResult<J> {
    let get = |k| js.get_static(&s, k);
    let [tools, position, policies, broker, errors] =
        js.read_slots(&input, ["tools", "position", "policies", "broker", "errors"])?;
    let fault = js.call_static(&s, "toolFaultSink", std::slice::from_ref(&errors))?;
    let execution = js.object()?;
    js.spread(&execution, get("executionHost")?)?;
    js.set_static(&execution, "fault", &fault)?;
    let by_name = js.call_static(&s, "index", std::slice::from_ref(&tools))?;
    for (key, value) in [
        ("tools", tools),
        ("position", position),
        ("policies", policies),
        ("broker", broker),
        ("errors", errors),
        ("fault", fault),
        ("executionHost", execution),
        ("byName", by_name),
        ("slots", js.new_instance("Map", &[])?),
        ("next", js.number(0.)),
        ("input", input.clone()),
        ("notify", js.undefined()),
        ("execution", js.undefined()),
        ("ended", js.undefined()),
        ("policy", js.undefined()),
        ("around", js.undefined()),
        ("context", bind_shared(js, "authority-context", &s, authority::context)?),
        ("run", bind_shared(js, "child-run", &s, run)?),
        ("deadline", bind_shared(js, "child-deadline", &s, deadline)?),
        ("shutdown", js.new_instance("AbortController", &[])?),
        ("cancel", bind_shared(js, "child-cancel", &s, cancel)?),
    ] {
        js.set_static(&s, key, &value)?;
    }
    follow(js, [s.clone(), js.get_static(&input, "signal")?, js.undefined()])?;
    let binding = js.get_static(&get("host")?, "binding")?;
    let cap = capabilities(js, s.clone(), input.clone())?;
    let port = js.call_static(
        &s,
        "runProgramPort",
        &[binding, attachment, cap, js.get_static(&input, "publication")?],
    )?;
    js.call_static(
        &s,
        "attachNestedToolPort",
        &[get("parent")?, port, bind_shared(js, "child-follow", &s, follow)?],
    )?;
    bind_shared(js, "child-close", &s, close)
}

fn cancel<J: Js>(js: J, [s, _, _]: [J::Value; 3]) -> JsResult<J> {
    let shutdown = js.get_static(&s, "shutdown")?;
    let abort = js.get_static(&shutdown, "abort")?;
    let reason = js.get_static(&js.get_static(&s, "execution")?, "reason")?;
    // run-program-host.ts:66
    js.invoke(&abort, &shutdown, &[reason])
        .or_else(|e| js.member_failure(&abort, "shutdown.abort", e))
}

fn detach<J: Js>(js: J, s: &J::Value, optional: bool) -> JsResult<J, ()> {
    let signal = js.get_static(s, "execution")?;
    if !js.nullish(&signal) {
        let label = if optional {
            "execution?.removeEventListener"
        } else {
            "execution.removeEventListener"
        };
        // run-program-host.ts:68,121
        js.call_labeled(
            &signal,
            ("removeEventListener", label),
            &[js.string("abort"), js.get_static(s, "cancel")?],
        )?;
    }
    Ok(())
}

fn follow<J: Js>(js: J, [s, signal, _]: [J::Value; 3]) -> JsResult<J> {
    detach(js, &s, true)?;
    js.set_static(&s, "execution", &signal)?;
    if js.type_of(&js.get_static(&live(js, "AbortSignal")?, "any")?) != Type::Function {
        if js.truthy(&js.get_static(&signal, "aborted")?) {
            cancel(js, [s, js.undefined(), js.undefined()])?;
        } else {
            // run-program-host.ts:72
            js.call_labeled(
                &signal,
                ("addEventListener", "signal.addEventListener"),
                &[
                    js.string("abort"),
                    js.get_static(&s, "cancel")?,
                    js.record_static(&[("once", js.boolean(true))])?,
                ],
            )?;
        }
    }
    Ok(js.undefined())
}

fn children<J: Js>(js: J, s: &J::Value) -> JsResult<J> {
    let fallback = || js.get_static(&js.get_static(s, "shutdown")?, "signal");
    if js.type_of(&js.get_static(&live(js, "AbortSignal")?, "any")?) != Type::Function {
        return fallback();
    }
    let signals = live(js, "AbortSignal")?;
    let any = js.get_static(&signals, "any")?;
    let args = js.array(&[js.get_static(s, "execution")?, fallback()?])?;
    // run-program-host.ts:65
    js.invoke(&any, &signals, &[args])
        .or_else(|e| js.member_failure(&any, "AbortSignal.any", e))
}

fn run<J: Js>(js: J, [s, tool, _]: [J::Value; 3]) -> JsResult<J> {
    let position = js.get_static(&s, "position")?;
    let [turn, step] = js.read_slots(&position, ["turn", "step"])?;
    body::run(
        js,
        prepare::Prepared::Object(tool),
        js.get_static(&s, "executionHost")?,
        [
            turn,
            step,
            children(js, &s)?,
            js.undefined(),
            position,
            js.string("caller"),
        ],
    )
}

fn deadline<J: Js>(js: J, [s, tool, limit]: [J::Value; 3]) -> JsResult<J> {
    let signal = children(js, &s)?;
    let name = js.get_static(&js.get_static(&tool, "tool")?, "name")?;
    let teardown = js.get_static(&js.get_static(&s, "input")?, "teardownMs")?;
    let data = js.record_static(&[("state", s.clone()), ("tool", tool)])?;
    let invoke = bind_shared(js, "child-expiring", &data, |js, [data, signal, expired]| {
        let [s, tool] = js.read_slots(&data, ["state", "tool"])?;
        let position = js.get_static(&s, "position")?;
        let [turn, step] = js.read_slots(&position, ["turn", "step"])?;
        body::run(
            js,
            prepare::Prepared::Object(tool),
            js.get_static(&s, "executionHost")?,
            [turn, step, signal, expired, position, js.string("caller")],
        )
    })?;
    js.call_static(&s, "runToolDeadline", &[signal, limit, name, teardown, invoke])
}

fn error<J: Js>(js: J, [s, id, _]: [J::Value; 3]) -> JsResult<J> {
    at(js, &js.get_static(&s, "errors")?, &id)
}
fn remember<J: Js>(js: J, [s, cause, _]: [J::Value; 3]) -> JsResult<J> {
    // run-program-host.ts:81,115
    let length = js.call_labeled(&js.get_static(&s, "errors")?, ("push", "errors.push"), &[cause])?;
    Ok(js.number(js.numeric(&length).unwrap_or(f64::NAN) - 1.))
}

fn authorize<J: Js>(js: J, [s, actions, _]: [J::Value; 3]) -> JsResult<J> {
    let get = |k| js.get_static(&s, k);
    let mut policy = get("policy")?;
    if js.nullish(&policy) {
        let capabilities = js.record_static(&[
            ("lifecycle", js.undefined()),
            ("context", get("context")?),
            ("replace", bind_shared(js, "authority-replace", &s, authority::replace)?),
            ("fault", get("fault")?),
            ("getError", bind_shared(js, "child-error", &s, error)?),
            ("approve", js.undefined()),
        ])?;
        let cap = authority::policy(
            js,
            [s.clone(), capabilities, js.get_static(&get("input")?, "lifecycle")?],
        )?;
        policy = js.call_static(&s, "toolPolicyPort", &[get("policies")?, cap])?;
        js.set_static(&s, "policy", &policy)?;
    }
    js.call_static(&policy, "perform", &[actions])
}

fn around<J: Js>(js: J, [s, actions, deadline]: [J::Value; 3]) -> JsResult<J> {
    let get = |k| js.get_static(&s, k);
    let mut port = get("around")?;
    if js.nullish(&port) {
        // The first invocation captures the deadline for the entire chain.
        let data = js.record_static(&[("state", s.clone()), ("deadline", deadline)])?;
        let execute = bind_shared(js, "child-around-execute", &data, |js, [data, id, _]| {
            let [s, limit] = js.read_slots(&data, ["state", "deadline"])?;
            authority::around(js, [s, id, limit])
        })?;
        let cap = js.record_static(&[
            ("context", get("context")?),
            ("execute", execute),
            ("fault", get("fault")?),
            ("getError", bind_shared(js, "child-error", &s, error)?),
        ])?;
        port = js.call_static(&s, "runToolAround", &[get("policies")?, cap, get("executionHost")?])?;
        js.set_static(&s, "around", &port)?;
    }
    js.call_static(&port, "perform", &[actions])
}

fn review<J: Js>(js: J, s: J::Value, args: &[J::Value]) -> JsResult<J> {
    let [id, callbacks, result, hook] = std::array::from_fn(|i| args.get(i).cloned().unwrap_or_else(|| js.undefined()));
    let context = authority::context(js, [s.clone(), id, js.undefined()])?;
    let [policies, fault, input, host] = js.read_slots(&s, ["policies", "fault", "input", "executionHost"])?;
    js.call_static(
        &s,
        "reviewEffects",
        &[
            callbacks,
            result,
            context,
            policies,
            fault,
            hook,
            js.get_static(&input, "notifyResult")?,
            js.undefined(),
            host,
        ],
    )
}

fn close_around<J: Js>(js: J, s: &J::Value, reason: J::Value) -> JsResult<J> {
    let port = js.get_static(s, "around")?;
    if !js.nullish(&port) {
        js.call_static(&port, "close", &[reason])?;
    }
    js.set_static(s, "around", &js.undefined())?;
    Ok(js.undefined())
}
/// Why the port of this program answers no more calls, if it does.
pub(super) fn stopped<J: Js>(js: J, cap: &J::Value) -> JsResult<J, Option<Closed>> {
    let [ended, execution] = js.read_slots(&js.get_static(cap, "state")?, ["ended", "execution"])?;
    let aborted = || js.get_static(&execution, "aborted").map(|value| js.truthy(&value));
    Ok(if js.is_undefined(&ended) {
        aborted()?.then_some(Closed::Cancelled)
    } else if js.truthy(&ended) {
        Some(Closed::Ended)
    } else {
        Some(Closed::Cancelled)
    })
}

fn close<J: Js>(js: J, [s, reason, _]: [J::Value; 3]) -> JsResult<J> {
    let execution = js.get_static(&s, "execution")?;
    let aborted = js.truthy(&js.opt_get_static(&execution, "aborted")?);
    js.set_static(&s, "ended", &js.boolean(!aborted))?;
    detach(js, &s, false)?;
    let shutdown = js.get_static(&s, "shutdown")?;
    let abort = js.get_static(&shutdown, "abort")?;
    // run-program-host.ts:122
    js.invoke(
        &abort,
        &shutdown,
        &[js.new_instance("Error", &[js.string(label("/programClosed"))])?],
    )
    .or_else(|e| js.member_failure(&abort, "shutdown.abort", e))?;
    close_around(js, &s, reason.clone())?;
    let policy = js.get_static(&s, "policy")?;
    if !js.nullish(&policy) {
        js.call_static(&policy, "close", &[reason])?;
    }
    js.call_static(&js.get_static(&s, "slots")?, "clear", &[])?;
    Ok(js.undefined())
}

fn capabilities<J: Js>(js: J, s: J::Value, input: J::Value) -> JsResult<J> {
    js.record_static(&[
        ("state", s.clone()),
        ("wait", js.get_static(&input, "wait")?),
        (
            "observe",
            bind_shared(js, "child-observe", &s, |js, [s, notify, _]| {
                js.set_static(&s, "notify", &notify)?;
                Ok(js.undefined())
            })?,
        ),
        (
            "plainArguments",
            bind_shared(js, "authority-plain", &s, authority::plain)?,
        ),
        (
            "executePlain",
            js.variadic(&s, |js, s, args| {
                let [index, call, timeout] =
                    std::array::from_fn(|i| args.get(i).cloned().unwrap_or_else(|| js.undefined()));
                let packet = js.record_static(&[("call", call), ("timeout", timeout)])?;
                authority::plain_body(js, [s, index, packet])
            })?,
        ),
        ("prepare", bind_shared(js, "authority-prepare", &s, authority::prepare)?),
        ("authorize", bind_shared(js, "child-authorize", &s, authorize)?),
        (
            "checkpoint",
            bind_shared(js, "child-checkpoint", &s, |js, [s, _, call]| {
                // run-program-host.ts:103
                js.call_labeled(
                    &js.get_static(&s, "input")?,
                    ("checkpoint", "input.checkpoint"),
                    &[call, js.get_static(&s, "execution")?],
                )
            })?,
        ),
        ("execute", bind_shared(js, "authority-execute", &s, authority::execute)?),
        ("around", bind_shared(js, "child-around", &s, around)?),
        (
            "releaseAround",
            bind_shared(js, "child-release", &s, |js, [s, _, _]| {
                close_around(js, &s, js.new_instance("Error", &[js.string(label("/nestedClosed"))])?)
            })?,
        ),
        ("review", js.variadic(&s, review)?),
        (
            "sourceGeneration",
            bind_shared(js, "authority-source", &s, authority::source)?,
        ),
        ("error", bind_shared(js, "child-error", &s, error)?),
        (
            "childFailure",
            bind_shared(js, "child-failed", &s, reply::child_failure)?,
        ),
        ("rememberError", bind_shared(js, "child-remember", &s, remember)?),
        ("retained", js.get_static(&input, "retained")?),
    ])
}
