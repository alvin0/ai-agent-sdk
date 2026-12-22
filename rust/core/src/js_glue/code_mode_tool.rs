//! Code-mode tool definitions: limits, the model-facing surface, and program runs.

use super::{
    Js, JsResult, Type,
    callback::callback_with,
    code_mode_usage::{counted_bridge, program_failure, program_input},
    promise::{Scope, promise},
};
use std::slice::from_ref;

pub(super) const DEFAULT_TOOL_NAME: &str = "run_code";

/// Code-mode operations reached through the SDK glue.
pub(super) fn dispatch<J: Js>(js: J, method: &str, args: &J::Value, hooks: &J::Value) -> JsResult<J> {
    let first = js.get(args, "0")?;
    match method {
        "codeModeLimits" => limits(js, hooks, first),
        "codeModeTool" => {
            let result_only = js.truthy(&js.get(args, "1")?);
            create(js, hooks, first, result_only)
        }
        "codeModeCountedBridge" => counted_bridge(js, hooks, first, js.get(args, "1")?),
        "codeModeProvider" => super::code_mode_mcp::provider(js, hooks, first),
        _ => super::code_mode_mcp::tools(js, hooks, first),
    }
}

fn argument<J: Js>(js: J, args: &[J::Value], index: usize) -> J::Value {
    args.get(index).cloned().unwrap_or_else(|| js.undefined())
}

fn freeze<J: Js>(js: J, value: J::Value) -> JsResult<J> {
    js.call(&js.global_value("Object")?, "freeze", &[value])
}

fn respond<J: Js>(js: J, hooks: &J::Value, args: &[J::Value]) -> JsResult<J> {
    js.call(&js.get(hooks, "ToolError")?, "respondToModel", args)
}

/// Resolve partial limits; an invalid limit is a `RangeError`.
pub(super) fn limits<J: Js>(js: J, hooks: &J::Value, limits: J::Value) -> JsResult<J> {
    let limits = if js.is_undefined(&limits) { js.object()? } else { limits };
    // Preserve invalid explicit undefined and non-finite values across JSON.
    let input = js.object()?;
    let entries = js.call(&js.global_value("Object")?, "entries", &[limits])?;
    for entry in js.elements(&entries)? {
        let value = js.get(&entry, "1")?;
        let value = if js.type_of(&value) == Type::Number && js.numeric(&value) == Some(f64::INFINITY) {
            js.number(f64::MAX)
        } else if js.nullish(&value) {
            js.null()
        } else {
            value
        };
        js.set(&input, &js.text(&js.get(&entry, "0")?).unwrap_or_default(), &value)?;
    }
    match js.call(hooks, "callCodeMode", &[js.string("limits"), input]) {
        Ok(resolved) => freeze(js, resolved),
        Err(error) => {
            let error = js.caught(error)?;
            Err(js.throw(range_error(js, error)?))
        }
    }
}

fn range_error<J: Js>(js: J, error: J::Value) -> JsResult<J> {
    if !js.is_instance(&error, &js.global_value("Error")?)? {
        return Ok(error);
    }
    match js.text(&js.get(&error, "message")?) {
        Some(message) if message.starts_with("code mode limit ") => {
            js.new_instance("RangeError", &[js.string(&message)])
        }
        _ => Ok(error),
    }
}

/// A tool that runs model-written code through its executor and the granted port.
pub(super) fn create<J: Js>(js: J, hooks: &J::Value, options: J::Value, result_only: bool) -> JsResult<J> {
    let executor = js.get(&options, "executor")?;
    let prelude = js.get(&options, "prelude")?;
    let valid = !js.nullish(&executor)
        && js.type_of(&js.get(&executor, "execute")?) == Type::Function
        && js.type_of(&js.get(&executor, "id")?) == Type::String;
    if !valid {
        return Err(js.error(
            "TypeError",
            "createCodeModeTool requires an executor with an id and execute()",
        ));
    }
    let limits = limits(js, hooks, js.get(&options, "limits")?)?;
    let style = js.get(&executor, "callStyle")?;
    let surface = js.call(hooks, "callCodeMode", &[js.string("surface"), style])?;
    let state = js.record(&[
        ("hooks", hooks.clone()),
        ("executor", executor),
        ("prelude", prelude),
        ("limits", limits),
        ("surface", surface.clone()),
        ("resultOnly", js.boolean(result_only)),
    ])?;
    let definition = js.object()?;
    let name = js.get(&options, "name")?;
    let name = if js.nullish(&name) {
        js.string(DEFAULT_TOOL_NAME)
    } else {
        name
    };
    js.set(&definition, "name", &name)?;
    let description = js.get(&options, "description")?;
    let description = if js.nullish(&description) {
        js.get(&surface, "description")?
    } else {
        description
    };
    js.set(&definition, "description", &description)?;
    if !js.equal(&js.get(&options, "types")?, &js.boolean(false)) {
        js.set(
            &definition,
            "experimentalProgramContext",
            &callback_with(js, &state, context)?,
        )?;
    }
    js.set(&definition, "parameters", &parameters(js, &surface)?)?;
    js.set(&definition, "parse", &callback_with(js, &state, parse)?)?;
    let execute = callback_with(js, &state, |js, state, args| {
        let input = [argument(js, args, 0), argument(js, args, 1)];
        promise(js, |scope| async move { execute(js, &scope, state, input).await })
    })?;
    js.set(&definition, "execute", &execute)?;
    js.call(hooks, "defineTool", &[definition])
}

/// The program context: the surface preamble plus the granted catalog's types.
fn context<J: Js>(js: J, state: J::Value, args: &[J::Value]) -> JsResult<J> {
    let hooks = js.get(&state, "hooks")?;
    let style = js.get(&js.get(&state, "executor")?, "callStyle")?;
    let style = if js.nullish(&style) { js.string("await") } else { style };
    let options = js.record(&[("callStyle", style)])?;
    let types = js.call(&hooks, "renderCodeModeTypes", &[argument(js, args, 0), options])?;
    let preamble = js.get(&js.get(&state, "surface")?, "context")?;
    Ok(js.string(&format!(
        "{}{}",
        js.text(&preamble).unwrap_or_default(),
        js.text(&types).unwrap_or_default()
    )))
}

fn parameters<J: Js>(js: J, surface: &J::Value) -> JsResult<J> {
    let code = js.record(&[("type", js.string("string")), ("description", js.get(surface, "body")?)])?;
    js.record(&[
        ("type", js.string("object")),
        ("properties", js.record(&[("code", code)])?),
        ("required", js.array(&[js.string("code")])?),
        ("additionalProperties", js.boolean(false)),
    ])
}

fn parse<J: Js>(js: J, state: J::Value, args: &[J::Value]) -> JsResult<J> {
    let raw = argument(js, args, 0);
    let code = if js.type_of(&raw) == Type::Object {
        js.get(&raw, "code")?
    } else {
        js.undefined()
    };
    let hooks = js.get(&state, "hooks")?;
    let limits = js.get(&state, "limits")?;
    let fits = js.type_of(&code) == Type::String && {
        let max = js.get(&limits, "maxSourceBytes")?;
        js.truthy(&js.call(&hooks, "callCodeMode", &[js.string("sourceFits"), code.clone(), max])?)
    };
    if !fits {
        let max = js.global_call("String", &[js.get(&limits, "maxSourceBytes")?])?;
        let message = format!(
            "code must be a string of at most {} bytes",
            js.text(&max).unwrap_or_default()
        );
        return Err(js.error("Error", &message));
    }
    js.record(&[("code", code)])
}

async fn execute<J: Js>(js: J, scope: &Scope<J>, state: J::Value, [args, context]: [J::Value; 2]) -> JsResult<J> {
    let hooks = js.get(&state, "hooks")?;
    let port = js.call(&hooks, "experimentalNestedToolPort", from_ref(&context))?;
    if js.is_undefined(&port) {
        let message = js.string("code execution is not enabled for this session");
        return Err(js.throw(respond(js, &hooks, &[message, js.string("PROGRAM_NOT_GRANTED")])?));
    }
    let catalog = js.call(&port, "catalog", &[])?;
    let counted = counted_bridge(js, &hooks, port.clone(), catalog.clone())?;
    let frame = js.record(&[
        ("state", state.clone()),
        ("args", args),
        ("context", context),
        ("port", port),
        ("catalog", catalog),
        ("counted", counted),
    ])?;
    let handler = callback_with(js, &frame, |js, frame, _| {
        promise(js, |scope| async move { run(js, &scope, &frame).await })
    })?;
    let running = js.call(&hooks, "runCodeMode", &[js.get(&state, "limits")?, handler]);
    let output = scope.wait_result(running).await?;
    settle(js, &state, &frame, output)
}

/// One executor run; an executor failure is reported as the program's own error.
async fn run<J: Js>(js: J, scope: &Scope<J>, frame: &J::Value) -> JsResult<J> {
    let state = js.get(frame, "state")?;
    let counted = js.get(frame, "counted")?;
    let attempt: JsResult<J> = async {
        let port = js.get(frame, "port")?;
        let request = js.record(&[
            ("code", js.get(&js.get(frame, "args")?, "code")?),
            ("catalog", js.get(frame, "catalog")?),
            ("limits", js.get(&state, "limits")?),
            ("signal", js.get(&js.get(frame, "context")?, "signal")?),
        ])?;
        let waits = js.get(&port, "experimentalOnWait")?;
        if js.truthy(&waits) {
            js.define(&request, "waits", &js.call(&waits, "bind", &[port])?)?;
        }
        let prelude = js.get(&state, "prelude")?;
        if !js.is_undefined(&prelude) {
            js.define(&request, "prelude", &prelude)?;
        }
        let executor = js.get(&state, "executor")?;
        let running = js.call(&executor, "execute", &[request, js.get(&counted, "bridge")?]);
        scope.wait_result(running).await
    }
    .await;
    let run = match attempt {
        Ok(run) => run,
        Err(_) => js.record(&[
            ("logs", js.array(&[])?),
            (
                "error",
                js.record(&[
                    ("code", js.string("EXECUTOR_FAILED")),
                    ("message", js.string("the code executor failed")),
                ])?,
            ),
        ])?,
    };
    let result = if js.truthy(&js.get(&run, "error")?) {
        js.undefined()
    } else {
        js.get(&run, "result")?
    };
    js.set(frame, "result", &result)?;
    program_input(js, &run, &js.get(&counted, "counts")?, &result)
}

fn settle<J: Js>(js: J, state: &J::Value, frame: &J::Value, output: J::Value) -> JsResult<J> {
    let hooks = js.get(state, "hooks")?;
    let result_only = js.truthy(&js.get(state, "resultOnly")?);
    let result = js.get(frame, "result")?;
    if js.is_undefined(&js.get(&output, "error")?) && !js.is_undefined(&result) {
        js.set(&output, "result", &result)?;
    }
    let error = js.get(&output, "error")?;
    if !js.is_undefined(&error) {
        let failure = if result_only {
            respond(js, &hooks, &[js.get(&error, "message")?, js.get(&error, "code")?])?
        } else {
            program_failure(js, &hooks, &output)?
        };
        return Err(js.throw(failure));
    }
    if result_only {
        return js.record(&[("result", js.get(&output, "result")?)]);
    }
    Ok(output)
}
