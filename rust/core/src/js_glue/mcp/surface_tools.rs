//! MCP remote tools as Core tool definitions and the routing of the authorization and catalog
//! surface operations.

use super::surface::{
    begin_attempt, callback_map, error_code, is_json_object, read_result, run_task, serialized_bytes, settle,
};
use super::{Js, JsResult, policy, text};
use crate::js_glue::{callback::bind_callback, promise::promise};
use crate::mcp::catalog;

pub(super) fn dispatch<J: Js>(js: J, action: &str, inputs: &J::Value, hooks: J::Value) -> JsResult<J> {
    let at = |index: &'static str| js.get_static(inputs, index);
    match action {
        "bridgeRemoteTool" => bridge_remote_tool(js, &hooks, [at("0")?, at("1")?, at("2")?]),
        "authenticationSucceeded" => {
            let host = at("0")?;
            let kind = js
                .text(&js.get_static(&host, "authenticationKind")?)
                .unwrap_or_default();
            if catalog::records_authentication(&kind) {
                let handles = begin_attempt(js, &hooks, super::surface_auth::authenticate(js, &host)?)?;
                settle(js, &handles, "success", &[])?;
            }
            Ok(js.undefined())
        }
        "authenticationFailed" => super::surface_auth::authentication_failed(js, &hooks, &at("0")?, at("1")?),
        "connectAuthorization" => {
            super::surface_auth::connect_authorization(js, hooks, [at("0")?, at("1")?, at("2")?, at("3")?])
        }
        "toolAuthorization" => super::surface_auth::tool_authorization(js, hooks, [at("0")?, at("1")?, at("2")?]),
        "unauthorizedTool" => {
            let values = [at("0")?, at("1")?, at("2")?];
            promise(js, move |scope| async move {
                scope
                    .wait_result(super::surface_auth::unauthorized_tool(js, hooks, values))
                    .await?;
                Ok(js.undefined())
            })
        }
        "enqueueToolSync" => {
            super::surface_catalog::enqueue_tool_sync(js, hooks, [at("0")?, at("1")?, at("2")?, at("3")?])
        }
        "selectRemoteTools" => super::c1c_catalog_policy::select(js, &at("0")?, &at("1")?, &hooks),
        "swapTools" => super::surface_catalog::swap_tools(js, &hooks, &at("0")?, at("1")?),
        "bridgeTool" => super::surface_catalog::bridge_tool(js, &hooks, &at("0")?, [at("1")?, at("2")?]),
        "clearTools" => {
            let record = at("1")?;
            super::surface_catalog::clear_tools(js, &at("0")?, js.is_undefined(&record) || js.truthy(&record))
        }
        "bumpCatalogRevision" => super::surface_catalog::bump_revision(js, &at("0")?),
        _ => Err(js.error("TypeError", "Unknown MCP surface operation")),
    }
}

pub(super) fn hook<J: Js>(js: J, hooks: &J::Value, name: &str, args: &[J::Value]) -> JsResult<J> {
    js.invoke(&js.get(hooks, name)?, &js.undefined(), args)
}

pub(super) fn bridge_remote_tool<J: Js>(js: J, hooks: &J::Value, [owner, name, remote]: [J::Value; 3]) -> JsResult<J> {
    let target = js.record_static(&[
        ("owner", owner.clone()),
        ("remote", remote.clone()),
        ("generation", js.call_static(&owner, "generation", &[])?),
        ("hooks", hooks.clone()),
    ])?;
    let input = js.get_static(&remote, "inputSchema")?;
    let parameters = if is_json_object(js, hooks, &input)? {
        clone(js, js.get_static(&remote, "inputSchema")?)?
    } else {
        js.record_static(&[
            ("type", js.string("object")),
            ("additionalProperties", js.boolean(true)),
        ])?
    };
    let summary = description(js, &owner, &remote)?;
    let definition = js.record_static(&[("name", name), ("description", summary), ("parameters", parameters)])?;
    let output = js.get_static(&remote, "outputSchema")?;
    if is_json_object(js, hooks, &output)? {
        let content = clone(js, js.get_static(&remote, "outputSchema")?)?;
        let shape = catalog::output_schema(serde_json::Value::Null);
        let schema = js.parse(js.string(&shape.to_string()))?;
        js.set(&js.get_static(&schema, "properties")?, "structuredContent", &content)?;
        js.define(&definition, "experimentalOutputSchema", &schema)?;
    }
    js.define(&definition, "timeoutMs", &js.get_static(&owner, "toolCallTimeoutMs")?)?;
    attach_callbacks(js, hooks, &definition, &target)?;
    let trusted = js.equal(&js.get_static(&owner, "trustReadOnlyAnnotations")?, &js.boolean(true));
    if catalog::concurrency_safe(trusted, || {
        Ok::<_, J::Error>(js.equal(
            &js.opt_get_static(&js.get_static(&remote, "annotations")?, "readOnlyHint")?,
            &js.boolean(true),
        ))
    })? {
        js.define(
            &definition,
            "isConcurrencySafe",
            &js.function(move |_| Ok(js.boolean(true)))?,
        )?;
    }
    Ok(definition)
}

fn attach_callbacks<J: Js>(js: J, hooks: &J::Value, definition: &J::Value, target: &J::Value) -> JsResult<J, ()> {
    let parse = bind_callback(js, hooks, move |[hooks, raw, _]| {
        if !is_json_object(js, &hooks, &raw)? {
            return Err(js.error("TypeError", "MCP tool arguments must be a JSON object"));
        }
        Ok(raw)
    })?;
    js.set_static(definition, "parse", &parse)?;
    let execute = bind_callback(js, target, move |[target, args, context]| {
        execute_remote_tool(js, target, args, context)
    })?;
    js.set_static(definition, "execute", &execute)?;
    let render = bind_callback(js, &js.undefined(), move |[_, value, _]| {
        policy(js, "renderResult", js.record_static(&[("value", value)])?)
    })?;
    js.set_static(definition, "render", &render)?;
    let meta = bind_callback(js, target, move |[target, _, _]| {
        let server = js.get(&js.get_static(&target, "owner")?, "serverName")?;
        let remote = js.get(&js.get_static(&target, "remote")?, "name")?;
        js.record_static(&[
            ("kind", js.string("mcp")),
            ("serverName", server),
            ("remoteToolName", remote),
        ])
    })?;
    js.set_static(definition, "meta", &meta)
}

fn clone<J: Js>(js: J, value: J::Value) -> JsResult<J> {
    js.invoke(&js.global_value("structuredClone")?, &js.undefined(), &[value])
}

fn description<J: Js>(js: J, owner: &J::Value, remote: &J::Value) -> JsResult<J> {
    let trimmed = js.opt_call(&js.get_static(remote, "description")?, "trim", &[])?;
    if js.truthy(&trimmed) {
        return Ok(trimmed);
    }
    let parts = [js.get_static(remote, "name")?, js.get_static(owner, "serverName")?];
    let [tool, server] = parts.map(|part| text(js, &[part]).map(|value| js.text(&value).unwrap_or_default()));
    Ok(js.string(&crate::mcp::client::fallback_description(&tool?, &server?)))
}

pub(super) fn execute_remote_tool<J: Js>(js: J, target: J::Value, args: J::Value, context: J::Value) -> JsResult<J> {
    promise(js, move |scope| async move {
        let owner = js.get_static(&target, "owner")?;
        let hooks = js.get_static(&target, "hooks")?;
        let generation = js.get_static(&target, "generation")?;
        check_generation(js, &target, &owner, &generation)?;
        let facts = [
            js.get_static(&context, "logger")?,
            js.get_static(&owner, "integrationFamily")?,
            js.string("tool-call"),
        ];
        let handles = begin_attempt(js, &hooks, facts)?;
        let call = js.record_static(&[
            ("hooks", hooks.clone()),
            ("owner", owner.clone()),
            ("generation", generation.clone()),
            ("remote", js.get_static(&target, "remote")?),
            ("args", args),
            ("context", context.clone()),
            ("timeout", js.get_static(&owner, "toolCallTimeoutMs")?),
        ])?;
        let outcome = scope.wait_result(remote_task(js, &call)).await;
        let thrown = match outcome {
            Ok(result) => {
                settle(js, &handles, "success", &[])?;
                return Ok(result);
            }
            Err(thrown) => thrown,
        };
        let error = js.caught(thrown)?;
        if js.truthy(&js.get(&js.get_static(&context, "signal")?, "aborted")?) {
            settle(js, &handles, "abort", &[])?;
        } else {
            settle(js, &handles, "failAttempt", &[error_code(js, &hooks, error.clone())?])?;
            settle(js, &handles, "failOperation", &[error_code(js, &hooks, error.clone())?])?;
        }
        let failure = js.call_static(&owner, "authorizationFailure", &[generation, error.clone()]);
        scope.wait_result(failure).await?;
        Err(js.throw(error))
    })
}

fn check_generation<J: Js>(js: J, target: &J::Value, owner: &J::Value, generation: &J::Value) -> JsResult<J, ()> {
    if let Err(reason) = catalog::generation(js.equal(generation, &js.call_static(owner, "generation", &[])?)) {
        let hooks = js.get_static(target, "hooks")?;
        let codes = js.get_static(&hooks, "EXPERIMENTAL_NESTED_TOOL_ERROR_CODES")?;
        let message = js.string(reason);
        let args = [message, js.get_static(&codes, "STALE_CATALOG")?];
        return Err(js.throw(js.call(&js.get_static(&hooks, "ToolError")?, "respondToModel", &args)?));
    }
    if js.is_undefined(generation) {
        let server = js
            .text(&text(js, &[js.get_static(owner, "serverName")?])?)
            .unwrap_or_default();
        return Err(js.error("Error", &catalog::disconnected(&server)));
    }
    Ok(())
}

/// Calls the remote tool through the Rust task; a remote error result becomes `McpRemoteToolError`.
fn remote_task<J: Js>(js: J, call: &J::Value) -> JsResult<J> {
    let call = call.clone();
    promise(js, move |scope| async move {
        let hooks = js.get_static(&call, "hooks")?;
        let (owner, remote) = (js.get_static(&call, "owner")?, js.get_static(&call, "remote")?);
        let invoke = bind_callback(js, &call, move |[call, _, _]| call_remote_tool(js, call))?;
        let read = bind_callback(js, &call, move |[call, _, _]| {
            let result = js.get_static(&call, "result")?;
            if js.equal(&js.get_static(&result, "isError")?, &js.boolean(true)) {
                return js.record_static(&[("isError", js.boolean(true))]);
            }
            let fields = read_result(js, &js.get_static(&call, "hooks")?, &result)?;
            js.set_static(&call, "validated", &fields)?;
            js.record_static(&[("result", project(js, &fields, None)?)])
        })?;
        let callbacks = callback_map(js, [("callRemoteTool", invoke), ("readRemoteToolResult", read)])?;
        let input = js.record_static(&[
            ("serverName", js.get_static(&owner, "serverName")?),
            ("toolName", js.get_static(&remote, "name")?),
            ("maxBytes", js.get_static(&owner, "maxToolResultBytes")?),
        ])?;
        let signal = js.get(&js.get_static(&call, "context")?, "signal")?;
        let task = run_task(
            js,
            hooks.clone(),
            [js.string("remoteTool"), input, callbacks, signal],
            false,
        );
        let reply = scope.wait_result(task).await?;
        if js.has(&reply, "remoteError")? {
            let args = [
                js.get_static(&owner, "serverName")?,
                js.get_static(&remote, "name")?,
                js.get_static(&call, "result")?,
            ];
            return Err(js.throw(js.construct(&js.get_static(&hooks, "McpRemoteToolError")?, &args)?));
        }
        let selected = js.get_static(&reply, "result")?;
        let fields = js.get_static(&call, "validated")?;
        project(js, &selected, Some(&fields))
    })
}

// The task projects field slots through mcp::result::normalize. Payloads are already
// validated and byte counted. Keep them on this invocation until the task settles.
fn project<J: Js>(js: J, shape: &J::Value, fields: Option<&J::Value>) -> JsResult<J> {
    let result = js.object()?;
    let keys = js.call_static(&js.global_value("Object")?, "keys", std::slice::from_ref(shape))?;
    for key in js.elements(&keys)? {
        let name = js
            .text(&key)
            .ok_or_else(|| js.error("TypeError", "Expected a result field"))?;
        let value = match fields {
            Some(values) => js.get(values, &name)?,
            None => js.boolean(true),
        };
        js.define(&result, &name, &value)?;
    }
    Ok(result)
}

fn call_remote_tool<J: Js>(js: J, call: J::Value) -> JsResult<J> {
    promise(js, move |scope| async move {
        let context = js.get_static(&call, "context")?;
        let signal = js.get_static(&context, "signal")?;
        let remote = js.get_static(&call, "remote")?;
        let params = js.record_static(&[
            ("name", js.get_static(&remote, "name")?),
            ("arguments", js.get_static(&call, "args")?),
        ])?;
        let options = js.record_static(&[
            ("signal", signal.clone()),
            ("toolDefinition", remote),
            ("timeout", js.get_static(&call, "timeout")?),
        ])?;
        let pending = js.call(&js.get_static(&call, "generation")?, "callTool", &[params, options])?;
        let raced = hook(js, &js.get_static(&call, "hooks")?, "raceAbort", &[pending, signal]);
        let result = scope.wait_result(raced).await?;
        js.set_static(&call, "result", &result)?;
        js.record_static(&[("bytes", serialized_bytes(js, result)?)])
    })
}
