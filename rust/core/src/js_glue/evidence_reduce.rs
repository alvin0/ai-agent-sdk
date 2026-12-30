//! Extractive evidence reduction. A reducer proposes line numbers; the agent
//! policy verifies them against the original text, which stays authoritative.

use super::{Js, JsResult, Type, promise::promise};

/// `[text, status, requiredLines]` the reducer may not alter.
fn authority<J: Js>(js: J, input: &J::Value, required: &J::Value) -> JsResult<J> {
    let lines = js.array(&[])?;
    let given = js.get_static(input, "requiredLines")?;
    let mut all = if js.nullish(&given) {
        Vec::new()
    } else {
        js.elements(&given)?
    };
    all.extend(js.elements(required)?);
    for line in all {
        js.call_static(&lines, "push", &[line])?;
    }
    js.record(&[
        ("text", js.get_static(input, "text")?),
        ("status", js.get_static(input, "status")?),
        ("requiredLines", lines),
    ])
}

pub(super) fn reduce<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let [input, reducer, required, hooks] = [
        js.get_static(args, "0")?,
        js.get_static(args, "1")?,
        js.get_static(args, "2")?,
        js.get_static(args, "3")?,
    ];
    js.call(&hooks, "requireAgentRuntime", &[])?;
    let authority = authority(js, &input, &required)?;
    let signal = js.get_static(&input, "signal")?;
    let task = {
        let (authority, hooks) = (authority.clone(), hooks.clone());
        js.function(move |_| verify(js, (reducer.clone(), signal.clone()), authority.clone(), hooks.clone()))?
    };
    let callbacks = js.record(&[("reduce", task)])?;
    let unaborted = js.get_static(&js.new_instance("AbortController", &[])?, "signal")?;
    js.call(
        &hooks,
        "agentTask",
        &[js.string("toolEvidenceReduce"), authority, callbacks, unaborted],
    )
}

/// Ask the reducer, then let the policy check its proposals against the authority.
fn verify<J: Js>(js: J, (reducer, signal): (J::Value, J::Value), authority: J::Value, hooks: J::Value) -> JsResult<J> {
    promise(js, move |scope| async move {
        js.call_static(&signal, "throwIfAborted", &[])?;
        let request = js.object()?;
        js.spread(&request, authority.clone())?;
        js.set_static(&request, "signal", &signal)?;
        let lines = js.call_static(&js.get_static(&authority, "requiredLines")?, "slice", &[])?;
        js.set_static(&request, "requiredLines", &lines)?;
        let candidate = scope.wait_result(js.call(&reducer, "reduce", &[request])).await?;
        js.call_static(&signal, "throwIfAborted", &[])?;
        let proposals = js.get_static(&candidate, "lines")?;
        let effect = js.function(move |[kind, value, _]| proposal(js, (&candidate, &proposals), &kind, &value))?;
        js.call(&hooks, "agentPolicy", &[js.string("evidenceVerify"), authority, effect])
    })
}

/// The proposal count when the status matches, or one proposed `[line, text]`.
fn proposal<J: Js>(
    js: J,
    (candidate, proposals): (&J::Value, &J::Value),
    kind: &J::Value,
    value: &J::Value,
) -> JsResult<J> {
    if js.text(kind).as_deref() == Some("count") {
        let status = js.get_static(candidate, "status")?;
        return if js.equal(&status, value) && js.is_array(proposals)? {
            js.get_static(proposals, "length")
        } else {
            Ok(js.null())
        };
    }
    let index = js.numeric(value).map(|index| index.to_string()).unwrap_or_default();
    let entry = js.get(proposals, &index)?;
    let line = js.get_static(&entry, "line")?;
    let text = js.get_static(&entry, "text")?;
    js.array(&[
        if js.type_of(&line) == Type::Number {
            line
        } else {
            js.null()
        },
        if js.type_of(&text) == Type::String {
            text
        } else {
            js.null()
        },
    ])
}

fn or_default<J: Js>(js: J, value: J::Value, fallback: f64) -> J::Value {
    if js.nullish(&value) { js.number(fallback) } else { value }
}

/// A reducer that asks a host-selected model for line numbers, with bounded JSON output.
pub(super) fn model_reducer<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let options = js.get_static(args, "0")?;
    let hooks = js.get_static(args, "1")?;
    let defaults = crate::tool_output::reduction::EvidenceModelLimits::default();
    let bounds = js.array(&[
        or_default(
            js,
            js.get_static(&options, "maxInputBytes")?,
            f64::from(defaults.max_input_bytes),
        ),
        or_default(
            js,
            js.get_static(&options, "maxOutputBytes")?,
            f64::from(defaults.max_output_bytes),
        ),
    ])?;
    let limits = js.call(&hooks, "agentPolicy", &[js.string("evidenceLimits"), bounds])?;
    let generate = js.get_static(&options, "generate")?;
    let reduce = js.function(move |[input, _, _]| {
        let (limits, generate, hooks) = (limits.clone(), generate.clone(), hooks.clone());
        promise(js, move |scope| async move {
            let (running, state) = ask_model(js, &input, (&limits, &generate), &hooks)?;
            scope.wait_result(running).await?;
            js.get_static(&state, "candidate")
        })
    })?;
    let reducer = js.record(&[("reduce", reduce)])?;
    js.call(&js.global_value("Object")?, "freeze", &[reducer])
}

/// Start the model task; its `parse` callback keeps the last candidate on the returned state.
fn ask_model<J: Js>(
    js: J,
    input: &J::Value,
    (limits, generate): (&J::Value, &J::Value),
    hooks: &J::Value,
) -> JsResult<J, (JsResult<J>, J::Value)> {
    let signal = js.get_static(input, "signal")?;
    let task = js.record(&[
        ("text", js.get_static(input, "text")?),
        ("status", js.get_static(input, "status")?),
        ("requiredLines", js.get_static(input, "requiredLines")?),
        ("limits", limits.clone()),
    ])?;
    let state = js.object()?;
    let ask = {
        let generate = generate.clone();
        js.function(move |[request, _, _]| {
            let forwarded = js.object()?;
            js.spread(&forwarded, request)?;
            js.set_static(&forwarded, "signal", &signal)?;
            js.invoke(&generate, &js.undefined(), &[forwarded])
        })?
    };
    let parse = {
        let state = state.clone();
        js.function(move |[output, _, _]| {
            let candidate = js.call(&js.global_value("JSON")?, "parse", &[output])?;
            js.set_static(&state, "candidate", &candidate)?;
            let object = js.type_of(&candidate) == Type::Object && !js.nullish(&candidate);
            Ok(js.boolean(object && js.has(&candidate, "status")? && js.has(&candidate, "lines")?))
        })?
    };
    let callbacks = js.record(&[("generate", ask), ("parse", parse)])?;
    let unaborted = js.get_static(&js.new_instance("AbortController", &[])?, "signal")?;
    let running = js.call(
        hooks,
        "agentTask",
        &[js.string("toolEvidenceModel"), task, callbacks, unaborted],
    );
    Ok((running, state))
}
