//! Keep server selection and completion on the same captured configuration.
use super::*;
use crate::js_glue::promise::{Scope, promise as run_async};

/// Capture one configuration. Return a function that runs a single call.
/// A server gives no position: the plan fixes it.
pub(super) fn prepare<J: Js>(js: J, [host, dispatch, input]: [J::Value; 3]) -> JsResult<J> {
    let [source, server] = js.read_slots(&input, ["0", "1"])?;
    let config = js.object()?;
    js.spread(&config, source)?;
    let policies = js.get_static(&config, "interceptors")?;
    if js.truthy(&policies) {
        let capture = js.get_static(&host, "captureInterceptor")?;
        js.extend(
            &config,
            &[("interceptors", js.call_static(&policies, "map", &[capture])?)],
        )?;
    }
    let owner = js.object()?;
    js.spread(&owner, host)?;
    js.extend(&owner, &[("config", config), ("dispatch", dispatch)])?;
    let position = setup(js, &owner)?;
    if js.truthy(&server) {
        js.extend(&owner, &[("position", position)])?;
    }
    js.variadic(&owner, invoke)
}

fn invoke<J: Js>(js: J, host: J::Value, args: &[J::Value]) -> JsResult<J> {
    let [request, signal, mut position] =
        [0, 1, 2].map(|index| args.get(index).cloned().unwrap_or_else(|| js.undefined()));
    run_async(js, move |job| async move {
        if js.has(&host, "position")? {
            position = js.get_static(&host, "position")?;
        }
        require_destructurable(js, &request, "callId", "request")?;
        let fields = js.read_slots(&request, ["callId", "toolName", "rawArguments"])?;
        let [id, name, raw] = fields;
        let call = js.record_static(&[("callId", id), ("toolName", name), ("rawArguments", raw)])?;
        let state = js.record_static(&[
            ("host", host),
            ("call", call),
            ("signal", signal),
            ("position", position),
        ])?;
        drop(request);
        if !open(js, &state)? {
            return pipeline(js, &state);
        }
        let started = begin(js, &job, &state).await;
        let outcome = match started {
            Ok(Some(completion)) => {
                let (state, completion) = job.settle_bound(completion, state).await;
                let result = completion.and_then(|completion| finish(js, &state, &completion));
                close(js, &state)?;
                return result;
            }
            Ok(None) => pipeline(js, &state),
            Err(error) => Err(error),
        };
        close(js, &state)?;
        outcome
    })
}

/// Give a pending cancellation one turn, then run the tool.
async fn begin<J: Js>(js: J, job: &Scope<J>, state: &J::Value) -> JsResult<J, Option<J::Value>> {
    job.checkpoint().await?;
    let [host, scope, plan] = js.read_slots(state, ["host", "scope", "plan"])?;
    let signal = js.get_static(&scope, "signal")?;
    if js.truthy(&js.get_static(&signal, "aborted")?) {
        return Ok(None);
    }
    let reply = match execute(js, state) {
        Ok(reply) => reply,
        Err(error) => return js.record_static(&[("thrown", js.caught(error)?)]).map(Some),
    };
    let teardown = js.get_static(&plan, "teardown")?;
    js.call_static(&host, "settleSingleTool", &[reply, signal, teardown])
        .map(Some)
}

/// Send the call through the complete policy pipeline.
fn pipeline<J: Js>(js: J, state: &J::Value) -> JsResult<J> {
    let [host, call, signal, position] = js.read_slots(state, ["host", "call", "signal", "position"])?;
    let options = js.object()?;
    js.spread(&options, js.get_static(&host, "config")?)?;
    js.extend(&options, &[("call", call), ("signal", signal), ("position", position)])?;
    js.call_static(&host, "dispatch", &[options])
}

fn close<J: Js>(js: J, state: &J::Value) -> JsResult<J, ()> {
    let [deadline, scope] = js.read_slots(state, ["deadline", "scope"])?;
    js.invoke(&live(js, "clearTimeout")?, &js.undefined(), &[deadline])?;
    js.call_static(&scope, "dispose", &[])?;
    Ok(())
}

/// The Rust plan for a packet of call or completion facts.
fn plan<J: Js>(js: J, facts: J::Value) -> JsResult<J> {
    let packet = js.text(&js.stringify(facts)?).unwrap_or_default();
    js.parse(js.string(&crate::tool::single::dispatch(&packet)))
}

fn setup<J: Js>(js: J, host: &J::Value) -> JsResult<J> {
    let config = js.get_static(host, "config")?;
    let catalog = js.get_static(&config, "catalog")?;
    let facts = server::facts(js, [config, js.get_static(host, "ToolRegistry")?, js.undefined()])?;
    let effect = plan(js, facts)?;
    let [turn, step] = js.read_slots(&effect, ["turn", "step"])?;
    js.extend(host, &[("catalog", catalog), ("effect", effect)])?;
    js.record_static(&[("turn", turn), ("step", step)])
}

fn expire<J: Js>(js: J, [state, _, _]: [J::Value; 3]) -> JsResult<J> {
    let [timer, plan] = js.read_slots(&state, ["timer", "plan"])?;
    let method = js.get_static(&timer, "abort")?;
    let constructor = live(js, "DOMException")?;
    let reason = js.construct(&constructor, &js.read_slots(&plan, ["reason", "name"])?)?;
    js.invoke(&method, &timer, &[reason])
}

/// Select the tool and arm its deadline. Return false for the full pipeline.
fn open<J: Js>(js: J, state: &J::Value) -> JsResult<J, bool> {
    let [host, call, signal] = js.read_slots(state, ["host", "call", "signal"])?;
    let get = |key| js.get_static(&host, key);
    let effect = get("effect")?;
    if matches(js, &effect, "kind", "pipeline")? {
        return Ok(false);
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
        return Ok(false);
    }
    let timer = js.new_instance("AbortController", &[])?;
    let scope = js.call_static(&host, "runAbortScope", &[timer.clone(), signal])?;
    js.extend(
        state,
        &[
            ("candidate", candidate),
            ("timer", timer),
            ("scope", scope),
            ("plan", plan.clone()),
        ],
    )?;
    let timeout = js.get_static(&plan, "timeout")?;
    let deadline = if js.equal(&timeout, &js.null()) {
        js.undefined()
    } else {
        let set = live(js, "setTimeout")?;
        let expire = bind_shared(js, "single-expire", state, expire)?;
        js.invoke(&set, &js.undefined(), &[expire, js.get_static(&plan, "timeout")?])?
    };
    if js.type_of(&deadline) == Type::Object {
        js.opt_call(&deadline, "unref", &[])?;
    }
    js.extend(state, &[("deadline", deadline)])?;
    Ok(true)
}

fn execute<J: Js>(js: J, state: &J::Value) -> JsResult<J> {
    let [host, call, candidate, position, scope] =
        js.read_slots(state, ["host", "call", "candidate", "position", "scope"])?;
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

fn finish<J: Js>(js: J, state: &J::Value, completion: &J::Value) -> JsResult<J> {
    let [host, limits, timer, signal, scope] = js.read_slots(state, ["host", "plan", "timer", "signal", "scope"])?;
    let reply = if js.truthy(completion) && js.has(completion, "reply")? {
        js.get_static(completion, "reply")?
    } else {
        js.undefined()
    };
    let packet = js.record_static(&[
        ("kind", js.string("finish")),
        ("timeout", js.get_static(&limits, "timeout")?),
        ("teardown", js.get_static(&limits, "teardown")?),
        ("expired", js.get_static(&js.get_static(&timer, "signal")?, "aborted")?),
        ("cancelled", js.get_static(&signal, "aborted")?),
        ("settled", js.boolean(!js.is_undefined(completion))),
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
                    js.get_static(&limits, "indent")?,
                    js.get_static(&host, "stringify")?,
                ],
            )?,
        ),
    ])?;
    let decision = plan(js, packet)?;
    let get = |key| js.get_static(&decision, key);
    match js.text(&get("kind")?).as_deref() {
        Some("throw") => Err(js.throw(server::exception(
            js,
            [completion.clone(), js.undefined(), js.undefined()],
        )?)),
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
