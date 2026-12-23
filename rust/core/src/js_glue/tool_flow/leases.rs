//! Per-run argument leases. Bound entries keep only the JS state reachable.
use super::prepare::Prepared;
use super::{Js, JsResult, batch, bind_shared};
use crate::js_glue::iterable;

pub(in crate::js_glue) fn open<J: Js>(js: J, state: &J::Value) -> JsResult<J, ()> {
    js.write_slot(state, "retireTimer", &bind_shared(js, "lease-retire", state, retire)?)?;
    js.write_slot(state, "forget", &bind_shared(js, "lease-forget", state, forget)?)
}
fn retire<J: Js>(js: J, [state, slot, _]: [J::Value; 3]) -> JsResult<J> {
    let timers = js.get_object_static(&state, "timers")?;
    let timer = js.call_static(&timers, "get", std::slice::from_ref(&slot))?;
    if js.truthy(&js.call_static(&timers, "delete", &[slot])?) {
        js.call_static(&timer, "dispose", &[])?;
    }
    Ok(js.undefined())
}

fn signal<J: Js>(js: J, state: &J::Value) -> JsResult<J> {
    let mut scope = js.get_object_static(state, "scopeHandle")?;
    if js.is_undefined(&scope) {
        let controller = js.construct(&js.get_object_static(&js.global()?, "AbortController")?, &[])?;
        let scoped = js.call_static(
            state,
            "runAbortScope",
            &[controller.clone(), js.get_object_static(state, "signal")?],
        )?;
        let [signal, dispose] = js.read_slots(&scoped, ["signal", "dispose"])?;
        scope = js.record_static(&[
            ("controller", controller),
            ("signal", signal.clone()),
            ("dispose", dispose),
        ])?;
        js.write_slot(state, "scopeHandle", &scope)?;
        return Ok(signal);
    }
    js.get_object_static(&scope, "signal")
}

fn current<J: Js>(js: J, [state, slot, _]: [J::Value; 3]) -> JsResult<J> {
    let book = js.get_object_static(&state, "book")?;
    if js.is_undefined(&book) {
        return Ok(js.undefined());
    }
    js.call_static(&book, "current", &[slot])
}

fn forget<J: Js>(js: J, [state, slot, head]: [J::Value; 3]) -> JsResult<J> {
    let [book, map] = js.read_slots(&state, ["book", "prepared"])?;
    if !js.is_undefined(&book) {
        let ids = js.call_static(&book, "retire", &[slot, head])?;
        iterable::for_each(js, &ids, |id| js.call_static(&map, "delete", &[id]).map(drop))?;
    }
    Ok(js.undefined())
}

pub(super) fn capability<J: Js>(js: J, [state, id, mut source]: [J::Value; 3]) -> JsResult<J> {
    if js.is_undefined(&source) {
        source = js.get_object_static(&state, "prepared")?;
    }
    let value = js.call_static(&source, "get", &[id])?;
    batch::capability(js, [value, source, state])
}

pub(super) fn store<J: Js>(js: J, [state, value, _]: [J::Value; 3]) -> JsResult<J> {
    let mut book = js.get_object_static(&state, "book")?;
    if js.is_undefined(&book) {
        let runtime = js.call_static(&state, "requireRustRuntime", &[])?;
        book = js.construct(&js.get_object_static(&runtime, "RunArgumentLeases")?, &[])?;
        js.write_slot(&state, "book", &book)?;
    }
    let method = js.get_object_static(&book, "acquire")?;
    let id = js.invoke(&method, &book, &[js.get_object_static(&value, "slot")?])?;
    js.call_static(&js.get_object_static(&state, "prepared")?, "set", &[id.clone(), value])?;
    Ok(id)
}

pub(super) fn release<J: Js>(js: J, [state, _, _]: [J::Value; 3]) -> JsResult<J> {
    js.call_static(&js.get_object_static(&state, "prepared")?, "clear", &[])?;
    let book = js.get_object_static(&state, "book")?;
    let free = js.opt_get_static(&book, "free")?;
    if !js.nullish(&free) {
        js.invoke(&free, &book, &[])?;
    }
    js.write_slot(&state, "book", &js.undefined())?;
    Ok(js.undefined())
}

fn track<J: Js>(js: J, [state, task, mut pending]: [J::Value; 3]) -> JsResult<J> {
    if js.is_undefined(&pending) {
        pending = js.get_object_static(&state, "inFlightTools")?;
    }
    js.call_static(&pending, "add", std::slice::from_ref(&task))?;
    let pair = js.array(&[pending, task.clone()])?;
    let remove = bind_shared(js, "lease-remove", &pair, |js, [pair, _, _]| {
        let [pending, task] = js.read_slots(&pair, ["0", "1"])?;
        js.call_static(&pending, "delete", &[task])?;
        Ok(js.undefined())
    })?;
    js.call_static(&task, "then", &[remove])?;
    Ok(task)
}

// Indexed synchronous calls can go directly into the ordered wave without
// allocating and immediately decoding a second result receipt.
pub(in crate::js_glue) enum Launch<V> {
    Ready(V),
    Receipt(V),
}

pub(in crate::js_glue) fn packet<J: Js>(
    js: J,
    effect: &J::Value,
    definition: J::Value,
    [state, parse, host]: [J::Value; 3],
) -> JsResult<J, Launch<J::Value>> {
    let request = js.get_object_static(effect, "call")?;
    let tool = super::prepare::prepare(js, [request, definition, parse])?;
    let [turn, step] = js.read_slots(effect, ["turn", "step"])?;
    let parent = signal(js, &state)?;
    launch(js, state, tool, [host, turn, step, parent, js.undefined()])
}

fn completed<J: Js>(js: J, [value, _, _]: [J::Value; 3]) -> JsResult<J> {
    js.record_static(&[("kind", js.string("result")), ("result", value)])
}

fn launch<J: Js>(
    js: J,
    state: J::Value,
    tool: Prepared<J::Value>,
    [host, turn, step, parent, pending]: [J::Value; 5],
) -> JsResult<J, Launch<J::Value>> {
    let execute = || {
        super::body::run(
            js,
            tool,
            host,
            [
                turn,
                step,
                parent,
                js.undefined(),
                js.get_object_static(&state, "logContext")?,
                js.undefined(),
            ],
        )
    };
    let task = match execute() {
        Ok(value) => value,
        Err(error) => {
            return js
                .call_static(&state, "fault", &[js.caught(error)?])
                .map(Launch::Receipt);
        }
    };
    if !js.is_instance(&task, &js.get_object_static(&js.global()?, "Promise")?)? {
        return Ok(Launch::Ready(task));
    }
    let done = js.call_static(
        &task,
        "then",
        &[
            js.entry("lease-completed", completed)?,
            js.get_object_static(&state, "fault")?,
        ],
    )?;
    track(js, [state, done, pending]).map(Launch::Receipt)
}

fn timed<J: Js>(js: J, state: J::Value, args: &[J::Value]) -> JsResult<J> {
    let [slot, tool, turn, step, deadline, parent, tracking, ..] = args else {
        return Err(js.error("TypeError", "Missing timed launch arguments"));
    };
    let signal = if js.is_undefined(parent) {
        signal(js, &state)?
    } else {
        parent.clone()
    };
    let run = || {
        let name = js.get_object_static(&js.get_object_static(tool, "tool")?, "name")?;
        let teardown = js.call_static(&state, "teardown", &[])?;
        let context = js.array(&[state.clone(), slot.clone(), tool.clone(), turn.clone(), step.clone()])?;
        let invoke = js.variadic(&context, invoke_timed)?;
        let pending = js.call_static(
            &state,
            "runToolDeadline",
            &[signal, deadline.clone(), name, teardown, invoke],
        )?;
        if !js.is_instance(&pending, &js.get_object_static(&js.global()?, "Promise")?)? {
            return Ok(pending);
        }
        let task = js.call_static(&pending, "catch", &[js.get_object_static(&state, "fault")?])?;
        track(js, [state.clone(), task, tracking.clone()])
    };
    run().or_else(|e| js.call_static(&state, "fault", &[js.caught(e)?]))
}

fn invoke_timed<J: Js>(js: J, context: J::Value, args: &[J::Value]) -> JsResult<J> {
    let [state, slot, tool, turn, step] = js.read_slots(&context, ["0", "1", "2", "3", "4"])?;
    let [signal, expired, wait, ..] = args else {
        return Err(js.error("TypeError", "Missing deadline arguments"));
    };
    batch::link(js, [js.get_object_static(&state, "programs")?, slot, wait.clone()])?;
    super::body::run(
        js,
        Prepared::Object(tool),
        js.get_object_static(&state, "executionHost")?,
        [
            turn,
            step,
            signal.clone(),
            expired.clone(),
            js.get_object_static(&state, "logContext")?,
            js.undefined(),
        ],
    )
}

// Engine methods can borrow the lease state for the duration of the call.
// Bind only the callbacks also passed to JS teardown and capability clients.
pub(in crate::js_glue) fn dispatch<J: Js>(js: J, state: J::Value, key: &str, args: &[J::Value]) -> JsResult<J> {
    let pair = || {
        [
            state.clone(),
            args.first().cloned().unwrap_or_else(|| js.undefined()),
            args.get(1).cloned().unwrap_or_else(|| js.undefined()),
        ]
    };
    match key {
        "toolSignal" => signal(js, &state),
        "current" => current(js, pair()),
        "launchTool" => {
            let [tool, turn, step, parent, ..] = args else {
                return Err(js.error("TypeError", "Missing launch arguments"));
            };
            let host = js.get_object_static(&state, "executionHost")?;
            match launch(
                js,
                state,
                Prepared::Object(tool.clone()),
                [
                    host,
                    turn.clone(),
                    step.clone(),
                    parent.clone(),
                    args.get(4).cloned().unwrap_or_else(|| js.undefined()),
                ],
            )? {
                Launch::Ready(value) => completed(js, [value, js.undefined(), js.undefined()]),
                Launch::Receipt(receipt) => Ok(receipt),
            }
        }
        "launchTimedTool" => timed(js, state, args),
        "track" => track(js, pair()),
        "store" => store(js, pair()),
        "forget" => forget(js, pair()),
        "retireTimer" => retire(js, pair()),
        "capability" => capability(js, pair()),
        _ => Err(js.error("TypeError", "Unknown tool lease operation")),
    }
}
