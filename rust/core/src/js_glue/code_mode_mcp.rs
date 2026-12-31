//! The code-mode provider and the single MCP-facing program tool.

use super::{
    Js, JsResult,
    callback::callback_with,
    code_mode_tool::{create, limits},
    promise::{Scope, promise},
};
use crate::code_mode::mcp;

fn argument<J: Js>(js: J, args: &[J::Value], index: usize) -> J::Value {
    args.get(index).cloned().unwrap_or_else(|| js.undefined())
}

fn freeze<J: Js>(js: J, value: J::Value) -> JsResult<J> {
    js.call(&js.global_value("Object")?, "freeze", &[value])
}

fn or<J: Js>(js: J, value: J::Value, fallback: impl FnOnce() -> J::Value) -> J::Value {
    if js.nullish(&value) { fallback() } else { value }
}

/// Shared executor infrastructure for a runtime or a single agent.
pub(super) fn provider<J: Js>(js: J, hooks: &J::Value, options: J::Value) -> JsResult<J> {
    let executor = js.get(&options, "executor")?;
    let prelude = js.get(&options, "prelude")?;
    let types = js.get(&options, "types")?;
    let resolved = limits(js, hooks, js.get(&options, "limits")?)?;
    let shared = js.object()?;
    js.spread(&shared, resolved)?;
    let shared = freeze(js, shared)?;
    let state = js.record(&[
        ("hooks", hooks.clone()),
        ("executor", executor.clone()),
        ("prelude", prelude),
        ("types", types),
        ("limits", shared.clone()),
    ])?;
    let create_tool = callback_with(js, &state, |js, state, args| {
        provider_tool(js, &state, argument(js, args, 0))
    })?;
    let provider = js.record(&[
        ("id", js.get(&executor, "id")?),
        ("limits", shared),
        ("createTool", create_tool),
    ])?;
    freeze(js, provider)
}

fn provider_tool<J: Js>(js: J, state: &J::Value, input: J::Value) -> JsResult<J> {
    let helpers = js.get(&input, "prelude")?;
    let helpers = if js.nullish(&helpers) {
        js.get(state, "prelude")?
    } else {
        helpers
    };
    let limits = js.object()?;
    js.spread(&limits, js.get(state, "limits")?)?;
    js.spread(&limits, js.get(&input, "limits")?)?;
    let options = js.record(&[
        ("executor", js.get(state, "executor")?),
        ("name", js.get(&input, "name")?),
        ("limits", limits),
    ])?;
    if !js.is_undefined(&helpers) {
        js.define(&options, "prelude", &helpers)?;
    }
    let types = js.get(state, "types")?;
    if !js.is_undefined(&types) {
        js.define(&options, "types", &types)?;
    }
    create(js, &js.get(state, "hooks")?, options, false)
}

/// Bytes left in the MCP description budget after `text`.
fn remaining<J: Js>(js: J, hooks: &J::Value, text: J::Value) -> JsResult<J> {
    let encoded = js.call(&js.new_instance("TextEncoder", &[])?, "encode", &[text])?;
    let budget = [js.string("mcpDescriptionBudget"), js.get(&encoded, "length")?];
    js.call(hooks, "callCodeMode", &budget)
}

fn below_zero<J: Js>(js: J, value: &J::Value) -> bool {
    js.numeric(value).is_some_and(|value| value < 0.0)
}

/// A single MCP-facing tool. Each request shares its catalog between registration and execution.
pub(super) fn tools<J: Js>(js: J, hooks: &J::Value, options: J::Value) -> JsResult<J> {
    if below_zero(js, &remaining(js, hooks, js.get(&options, "description")?)?) {
        return Err(js.error("TypeError", mcp::DESCRIPTION_TOO_LONG));
    }
    let tool_options = js.object()?;
    js.spread(&tool_options, options.clone())?;
    let name = or(js, js.get(&options, "name")?, || js.string(mcp::NAME));
    js.set(&tool_options, "name", &name)?;
    let program = create(js, hooks, tool_options, true)?;
    let room = remaining(js, hooks, js.get(&program, "description")?)?;
    let host = js.call(
        hooks,
        "experimentalCreateProgramHost",
        &[program.clone(), options.clone()],
    )?;
    let style = js.get(&js.get(&options, "executor")?, "callStyle")?;
    let state = js.record(&[
        ("hooks", hooks.clone()),
        ("program", program),
        ("room", room),
        ("style", or(js, style, || js.string("await"))),
    ])?;
    let catalog = js.object()?;
    js.spread(&catalog, view(js, &state, host.clone())?)?;
    let frame = js.record(&[("state", state), ("host", host)])?;
    let for_request = callback_with(js, &frame, |js, frame, args| {
        let bound = js.call(&js.get(&frame, "host")?, "snapshot", &[argument(js, args, 0)])?;
        view(js, &js.get(&frame, "state")?, bound)
    })?;
    js.set(&catalog, "experimentalForRequest", &for_request)?;
    freeze(js, catalog)
}

fn view<J: Js>(js: J, state: &J::Value, bound: J::Value) -> JsResult<J> {
    let hooks = js.get(state, "hooks")?;
    let program = js.get(state, "program")?;
    let registry = js.construct(&js.get(&hooks, "ToolRegistry")?, &[])?;
    let frame = js.record(&[("state", state.clone()), ("bound", bound)])?;
    let execute = callback_with(js, &frame, |js, frame, args| {
        let input = [argument(js, args, 0), argument(js, args, 1)];
        promise(js, |scope| async move { execute(js, &scope, &frame, input).await })
    })?;
    let tool = js.record(&[
        ("name", js.get(&program, "name")?),
        ("description", js.get(&program, "description")?),
        ("parameters", js.get(&program, "parameters")?),
        ("execute", execute),
    ])?;
    js.call(&registry, "register", &[tool])?;
    let catalog = js.object()?;
    for name in ["get", "has", "names", "executionMode"] {
        let method = js.get(&registry, name)?;
        js.set(
            &catalog,
            name,
            &js.call(&method, "bind", std::slice::from_ref(&registry))?,
        )?;
    }
    js.set(
        &catalog,
        "schemas",
        &callback_with(js, &frame, |js, frame, _| schemas(js, &frame))?,
    )?;
    Ok(catalog)
}

async fn execute<J: Js>(js: J, scope: &Scope<J>, frame: &J::Value, [args, context]: [J::Value; 2]) -> JsResult<J> {
    let hooks = js.get(&js.get(frame, "state")?, "hooks")?;
    let tool_error = js.get(&hooks, "ToolError")?;
    let outcome: JsResult<J> = async {
        let bound = js.get(frame, "bound")?;
        let result = scope.wait_result(js.call(&bound, "run", &[args, context])).await?;
        if js.truthy(&js.get(&result, "isError")?) {
            let error = js.get(&result, "error")?;
            let failure = [js.get(&error, "message")?, js.get(&error, "code")?];
            return Err(js.throw(js.call(&tool_error, "respondToModel", &failure)?));
        }
        js.get(&result, "value")
    }
    .await;
    let Err(error) = outcome else { return outcome };
    let error = js.caught(error)?;
    let answered = js.is_instance(&error, &tool_error)?
        && js.equal(&js.get(&error, "disposition")?, &js.string("respond-to-model"));
    if answered {
        return Err(js.throw(error));
    }
    let failure = js.call(&tool_error, "respondToModel", &[js.string(mcp::PRIVATE_FAILURE)])?;
    Err(js.throw(failure))
}

/// One schema whose description carries as many declarations as the budget allows.
fn schemas<J: Js>(js: J, frame: &J::Value) -> JsResult<J> {
    let state = js.get(frame, "state")?;
    let hooks = js.get(&state, "hooks")?;
    let program = js.get(&state, "program")?;
    let room = js.numeric(&js.get(&state, "room")?).unwrap_or_default();
    let max = mcp::space(room);
    let options = js.record(&[("callStyle", js.get(&state, "style")?), ("maxBytes", js.number(max))])?;
    let rendered = js
        .call(&js.get(frame, "bound")?, "descriptors", &[])
        .and_then(|descriptors| js.call(&hooks, "renderCodeModeTypes", &[descriptors, options]));
    let declarations = match rendered {
        Ok(text) => text,
        Err(error) => too_large(js, &hooks, js.caught(error)?, max)?,
    };
    let description = js.get(&program, "description")?;
    let description = if js.truthy(&declarations) {
        js.string(&mcp::describe(
            &js.text(&description).unwrap_or_default(),
            &js.text(&declarations).unwrap_or_default(),
        ))
    } else {
        description
    };
    let parameters = js.object()?;
    js.spread(&parameters, js.get(&program, "parameters")?)?;
    js.set(&parameters, "description", &declarations)?;
    let schema = js.record(&[
        ("name", js.get(&program, "name")?),
        ("description", description),
        ("parameters", parameters),
    ])?;
    js.array(&[schema])
}

/// A grant too large to declare keeps its message when that message fits.
fn too_large<J: Js>(js: J, hooks: &J::Value, error: J::Value, max: f64) -> JsResult<J> {
    let code = if js.is_instance(&error, &js.get(hooks, "ToolError")?)? {
        js.text(&js.get(&error, "code")?)
    } else {
        None
    };
    let recovery = mcp::recover(code.as_deref(), max, || {
        let message = js.get(&error, "message")?;
        let encoded = js.call(
            &js.new_instance("TextEncoder", &[])?,
            "encode",
            std::slice::from_ref(&message),
        )?;
        Ok::<_, J::Error>((message, js.numeric(&js.get(&encoded, "length")?)))
    })?;
    match recovery {
        mcp::Recovery::Propagate => Err(js.throw(error)),
        mcp::Recovery::Omit => Ok(js.string("")),
        mcp::Recovery::Explain(message) => Ok(message),
    }
}
