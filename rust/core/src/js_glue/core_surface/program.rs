//! `experimentalCreateProgramHost`: a host-issued program call scheduled with the same grant,
//! catalog snapshot and tool scheduler an agent round uses.

use super::super::{Js, JsResult, callback::bind_callback, promise::promise};
use super::{freeze, hook};

pub(super) fn create<J: Js>(js: J, hooks: J::Value, program: J::Value, options: J::Value) -> JsResult<J> {
    let state = capture_state(js, hooks, program, &options)?;
    let descriptors = bind_callback(js, &state, move |[state, _, _]| {
        let discovery = js.new_instance("AbortController", &[])?;
        let result = catalog(js, &state, js.get(&discovery, "signal")?).and_then(|tools| describe(js, &state, &tools));
        js.call(&discovery, "abort", &[])?;
        result
    })?;
    let run_call = bind_callback(js, &state, move |[state, args, context]| {
        let tools = catalog(js, &state, js.get(&context, "signal")?)?;
        run(js, state, tools, [args, context])
    })?;
    let snapshot = bind_callback(js, &state, move |[state, signal, _]| {
        let bound = js.record(&[("state", state.clone()), ("tools", catalog(js, &state, signal)?)])?;
        let descriptors = bind_callback(js, &bound, move |[bound, _, _]| {
            describe(js, &js.get(&bound, "state")?, &js.get(&bound, "tools")?)
        })?;
        let run_call = bind_callback(js, &bound, move |[bound, args, context]| {
            run(js, js.get(&bound, "state")?, js.get(&bound, "tools")?, [args, context])
        })?;
        js.record(&[("descriptors", descriptors), ("run", run_call)])
    })?;
    js.record(&[("descriptors", descriptors), ("run", run_call), ("snapshot", snapshot)])
}

/// The grant, local tools, sources and scheduler options captured once for every call.
fn capture_state<J: Js>(js: J, hooks: J::Value, program: J::Value, options: &J::Value) -> JsResult<J> {
    let name = js.get(&program, "name")?;
    let request = js.record(&[
        ("tool", name.clone()),
        ("allow", js.get(options, "allow")?),
        ("maxCalls", js.get(options, "maxCalls")?),
    ])?;
    let programs = hook(js, &hooks, "captureProgramGrants", &[js.array(&[request])?])?;
    let grant = js.call(&programs, "get", std::slice::from_ref(&name))?;
    let mut tools = vec![program];
    let extra = js.get(options, "tools")?;
    if !js.nullish(&extra) {
        tools.extend(js.elements(&extra)?);
    }
    let local = hook(js, &hooks, "captureToolDefinitions", &[js.array(&tools)?])?;
    let sources = hook(js, &hooks, "captureToolSources", &[js.get(options, "toolSources")?])?;
    let mut logger = js.get(options, "logger")?;
    if js.is_undefined(&logger) {
        logger = js.get(&hooks, "CLOSED_RUNTIME_LOGGER")?;
    }
    let mut approvals = js.get(options, "approvals")?;
    if js.is_undefined(&approvals) {
        approvals = hook(js, &hooks, "fixedApprovalBroker", &[js.string("deny")])?;
    }
    let checkpoint = js.get(options, "checkpoint")?;
    let interceptors = js.get(options, "interceptors")?;
    let interceptors = if js.nullish(&interceptors) {
        Vec::new()
    } else {
        js.elements(&interceptors)?
    };
    js.record(&[
        ("hooks", hooks),
        ("name", name),
        ("programs", programs),
        ("grant", grant),
        ("local", local),
        ("sources", sources),
        ("logger", logger),
        ("approvals", approvals),
        ("checkpoint", checkpoint),
        ("interceptors", freeze(js, js.array(&interceptors)?)?),
    ])
}

/// A registry of the local tools plus the tool sources' snapshot for one signal.
fn catalog<J: Js>(js: J, state: &J::Value, signal: J::Value) -> JsResult<J> {
    let hooks = js.get(state, "hooks")?;
    let registry = js.construct(&js.get(&hooks, "ToolRegistry")?, &[])?;
    for tool in js.elements(&js.get(state, "local")?)? {
        js.call(&registry, "register", &[tool])?;
    }
    let names = js.call(&registry, "names", &[])?;
    let snapshot = hook(
        js,
        &hooks,
        "snapshotToolSources",
        &[js.get(state, "sources")?, signal, js.get(state, "logger")?, names],
    )?;
    for tool in js.elements(&js.get(&snapshot, "tools")?)? {
        js.call(&registry, "register", &[tool])?;
    }
    Ok(registry)
}

fn describe<J: Js>(js: J, state: &J::Value, tools: &J::Value) -> JsResult<J> {
    let hooks = js.get(state, "hooks")?;
    let programs = js.get(state, "programs")?;
    let names = js.new_instance("Set", &[js.call(&programs, "keys", &[])?])?;
    let granted = hook(
        js,
        &hooks,
        "resolveGrant",
        &[js.get(state, "grant")?, tools.clone(), names],
    )?;
    let error = hook(js, &hooks, "grantSizeError", std::slice::from_ref(&granted))?;
    if js.truthy(&error) {
        let failure = js.call(
            &js.get(&hooks, "ToolError")?,
            "respondToModel",
            &[js.get(&error, "message")?, js.get(&error, "code")?],
        )?;
        return Err(js.throw(failure));
    }
    let values = js.call(&js.global_value("Array")?, "from", &[js.call(&granted, "values", &[])?])?;
    let mut described = Vec::new();
    for tool in js.elements(&values)? {
        if js.truthy(&tool) {
            described.push(hook(js, &hooks, "describe", &[tool])?);
        }
    }
    js.array(&described)
}

fn run<J: Js>(js: J, state: J::Value, tools: J::Value, [args, context]: [J::Value; 2]) -> JsResult<J> {
    promise(js, move |scope| async move {
        let hooks = js.get(&state, "hooks")?;
        let results = js.construct(&js.get(&hooks, "ProgramResultStore")?, &[])?;
        let outcome = match schedule(js, &state, (&tools, &results), [args, context]) {
            Ok(pending) => scope.wait_result(Ok(pending)).await,
            Err(error) => Err(error),
        };
        js.call(&results, "close", &[])?;
        js.get(&js.get(&outcome?, "results")?, "0")
    })
}

fn schedule<J: Js>(
    js: J,
    state: &J::Value,
    (tools, results): (&J::Value, &J::Value),
    [args, context]: [J::Value; 2],
) -> JsResult<J> {
    let hooks = js.get(state, "hooks")?;
    let trace = hook(js, &hooks, "createTraceId", &[])?;
    let call = js.record(&[
        ("callId", js.get(&context, "callId")?),
        ("toolName", js.get(state, "name")?),
        ("rawArguments", js.stringify(args)?),
    ])?;
    let position = js.record(&[
        ("turn", js.get(&context, "turn")?),
        ("step", js.get(&context, "step")?),
        ("runId", trace.clone()),
    ])?;
    let parent = js.record(&[
        ("traceId", trace),
        ("spanId", hook(js, &hooks, "createSpanId", &[])?),
        ("parentSpanId", js.null()),
    ])?;
    let input = js.record(&[
        ("calls", js.array(&[call])?),
        ("catalog", tools.clone()),
        ("position", position),
        ("signal", js.get(&context, "signal")?),
        ("history", js.construct(&js.get(&hooks, "History")?, &[])?),
        ("parentTrace", parent),
        ("publicErrorsOnly", js.boolean(true)),
        ("logger", js.get(state, "logger")?),
        ("approvals", js.get(state, "approvals")?),
        ("interceptors", js.get(state, "interceptors")?),
    ])?;
    let checkpoint = js.get(state, "checkpoint")?;
    if !js.is_undefined(&checkpoint) {
        js.define(&input, "checkpoint", &checkpoint)?;
    }
    let max = js
        .numeric(&js.get(&js.get(state, "grant")?, "maxCalls")?)
        .unwrap_or_default();
    let limits = js.record(&[
        ("programs", js.get(state, "programs")?),
        ("programResults", results.clone()),
        (
            "admissionLimit",
            js.number(crate::tool::grant::access::admission_limit(max)),
        ),
    ])?;
    hook(js, &hooks, "scheduleToolCalls", &[input, limits])
}
