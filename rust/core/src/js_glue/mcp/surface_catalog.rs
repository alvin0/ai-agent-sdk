//! The catalog refresh: serialized tool syncs per connection, limit checks, the tool swap in the
//! registry and the catalog revision published to state observers.

use super::surface::serialized_bytes;
use super::surface::{begin_attempt, error_code, settle};
use super::surface_tools::{bridge_remote_tool, hook};
use super::{Js, JsResult, freeze, policy, text};
use crate::js_glue::callback::bind_callback;
use std::slice::from_ref;

pub(super) fn enqueue_tool_sync<J: Js>(
    js: J,
    hooks: J::Value,
    [host, generation, supplied, signal]: [J::Value; 4],
) -> JsResult<J> {
    let mut start = js.get_static(&host, "catalogStart")?;
    let mut release = js.get_static(&host, "catalogRelease")?;
    if js.is_undefined(&start) {
        start = js.function5(move |args| start_sync(js, args))?;
        release = js.function(move |[host, _, _]| {
            pending(js, &host, -1.0)?;
            Ok(js.undefined())
        })?;
        js.set_static(&host, "catalogHooks", &hooks)?;
        js.set_static(&host, "catalogStart", &start)?;
        js.set_static(&host, "catalogRelease", &release)?;
    }
    pending(js, &host, 1.0)?;
    let queued = hook(
        js,
        &hooks,
        "queueCatalog",
        &[
            host.clone(),
            generation,
            supplied,
            signal,
            hooks.clone(),
            start,
            release,
        ],
    );
    if queued.is_err() {
        pending(js, &host, -1.0)?;
    }
    queued
}

fn pending<J: Js>(js: J, host: &J::Value, delta: f64) -> JsResult<J, ()> {
    let count = js
        .numeric(&js.get_static(host, "pendingToolSyncs")?)
        .unwrap_or_default();
    js.set_static(host, "pendingToolSyncs", &js.number(count + delta))
}

fn accepts<J: Js>(js: J, host: &J::Value, generation: &J::Value) -> JsResult<J, bool> {
    Ok(js.truthy(&js.call_static(host, "acceptsGeneration", from_ref(generation))?))
}

fn start_sync<J: Js>(js: J, [host, generation, supplied, caller, hooks]: [J::Value; 5]) -> JsResult<J> {
    if !accepts(js, &host, &generation)? {
        return Ok(js.undefined());
    }
    let logger = js.get_static(&js.get_static(&host, "options")?, "logger")?;
    let handles = if js.is_undefined(&logger) {
        None
    } else {
        Some(begin_attempt(
            js,
            &hooks,
            [
                logger,
                js.get_static(&host, "integrationFamily")?,
                js.string("catalog-refresh"),
            ],
        )?)
    };
    let finish = move |[host, generation, hooks, ok, response]: [J::Value; 5]| {
        let result = (|| {
            if !js.truthy(&ok) {
                return Err(js.throw(response));
            }
            let remote = js.get_static(&response, "tools")?;
            let outcome = if accepts(js, &host, &generation)? {
                swap_tools(js, &hooks, &host, remote)?;
                "success"
            } else {
                "abort"
            };
            if let Some(pair) = &handles {
                settle(js, pair, outcome, &[])?;
            }
            Ok(js.undefined())
        })();
        let Some(pair) = &handles else { return result };
        let Err(thrown) = result else { return result };
        let error = js.caught(thrown)?;
        for event in ["failAttempt", "failOperation"] {
            settle(js, pair, event, &[error_code(js, &hooks, error.clone())?])?;
        }
        Err(js.throw(error))
    };
    if !js.nullish(&supplied) {
        return finish([
            host,
            generation,
            hooks,
            js.boolean(true),
            js.record_static(&[("tools", supplied)])?,
        ]);
    }
    discover(js, [host, generation, hooks, caller], js.function5(finish)?)
}

fn discover<J: Js>(js: J, [host, generation, hooks, caller]: [J::Value; 4], callback: J::Value) -> JsResult<J> {
    // Bind generation references on the JS heap so a late reply cannot
    // retain the connection through a Rust closure cycle.
    let resume = js.bind_private(
        &callback,
        &[js.undefined(), host.clone(), generation.clone(), hooks.clone()],
    )?;
    let timeout = js.get_static(&host, "operationTimeoutMs")?;
    let message = text(
        js,
        &[
            js.string("MCP tool discovery exceeded "),
            timeout.clone(),
            js.string("ms"),
        ],
    )?;
    hook(
        js,
        &hooks,
        "listCatalog",
        &[generation, timeout, message, caller, resume],
    )
}

pub(super) fn swap_tools<J: Js>(js: J, hooks: &J::Value, host: &J::Value, remote: J::Value) -> JsResult<J> {
    let server = js.get_static(host, "serverName")?;
    // The connection constructor normalized both limits. Check count
    // before asking the host to serialize anything, including toJSON.
    let count = js.get_static(&remote, "length")?;
    let tools = js.get_static(host, "maxTools")?;
    catalog_bound(js, &server, (&count, &tools), false)?;
    let bytes = serialized_bytes(js, remote.clone())?;
    let cap = js.get_static(host, "maxCatalogBytes")?;
    catalog_bound(js, &server, (&bytes, &cap), true)?;
    let options = js.get_static(host, "options")?;
    let selected = hook(
        js,
        hooks,
        "selectRemoteTools",
        &[remote, js.get_static(&options, "toolFilter")?],
    )?;
    let prefixed = !js.equal(&js.get_static(&options, "prefixToolNames")?, &js.boolean(false));
    // The receiver owns immutable options. Keep live callbacks with that
    // receiver, never with a catalog snapshot or a particular generation.
    let mut owner = js.get_static(host, "catalogOwner")?;
    if js.is_undefined(&owner) {
        owner = tool_owner(js, hooks, host)?;
        js.set_static(host, "catalogOwner", &owner)?;
    }
    let prefix = tool_prefix(js, server, prefixed)?;
    // The plain catalog packet proves all row invariants before the old
    // generation is removed. Dynamic tools still need a staging registry.
    let snapshot = match super::surface_catalog_batch::definitions(js, (hooks, &owner), &prefix, &selected)? {
        Some(batch) => batch,
        None => {
            let next = js.construct(&js.get_static(hooks, "ToolRegistry")?, &[])?;
            let definitions = individual(js, (hooks, &owner), &prefix, &selected)?;
            let staged = hook(js, hooks, "registerCatalog", &[next, definitions])?;
            js.get_static(&staged, "snapshot")?
        }
    };
    let empty = js.numeric(&js.get_static(&snapshot, "length")?) == Some(0.0);
    clear_tools(js, host, false)?;
    let registry = js.get_static(host, "registry")?;
    let disposers = if !empty {
        let installed = hook(js, hooks, "registerCatalog", &[registry, snapshot])?;
        vec![js.get_static(&installed, "dispose")?]
    } else {
        Vec::new()
    };
    js.set_static(host, "toolDisposers", &js.array(&disposers)?)?;
    bump_revision(js, host)
}

fn catalog_bound<J: Js>(
    js: J,
    server: &J::Value,
    (value, limit): (&J::Value, &J::Value),
    bytes: bool,
) -> JsResult<J, ()> {
    if js
        .numeric(value)
        .zip(js.numeric(limit))
        .is_some_and(|(n, limit)| n <= limit)
    {
        return Ok(());
    }
    let (key, bound) = if bytes {
        ("bytes", "maxCatalogBytes")
    } else {
        ("count", "maxTools")
    };
    let facts = js.record_static(&[
        ("serverName", server.clone()),
        (key, value.clone()),
        (bound, limit.clone()),
    ])?;
    policy(js, "catalogLimit", facts)?;
    Ok(())
}

fn tool_prefix<J: Js>(js: J, server: J::Value, prefixed: bool) -> JsResult<J> {
    if !prefixed {
        return Ok(js.string(""));
    }
    let name = js.text(&text(js, &[server])?).unwrap_or_default();
    Ok(js.string(&crate::mcp::public_name(&name, "", prefixed)))
}

pub(super) fn bridge_tool<J: Js>(
    js: J,
    hooks: &J::Value,
    host: &J::Value,
    [name, remote]: [J::Value; 2],
) -> JsResult<J> {
    bridge_remote_tool(js, hooks, [tool_owner(js, hooks, host)?, name, remote])
}

fn tool_owner<J: Js>(js: J, hooks: &J::Value, host: &J::Value) -> JsResult<J> {
    let options = js.get_static(host, "options")?;
    let current = bind_callback(js, host, move |[host, _, _]| js.get_static(&host, "current"))?;
    let state = js.record_static(&[("host", host.clone()), ("hooks", hooks.clone())])?;
    let failure = bind_callback(js, &state, move |[state, generation, error]| {
        let (host, hooks) = (js.get_static(&state, "host")?, js.get_static(&state, "hooks")?);
        super::surface_auth::tool_authorization(js, hooks, [host, generation, error])
    })?;
    js.record_static(&[
        ("serverName", js.get_static(host, "serverName")?),
        ("toolCallTimeoutMs", js.get_static(host, "toolCallTimeoutMs")?),
        ("maxToolResultBytes", js.get_static(host, "maxToolResultBytes")?),
        ("integrationFamily", js.get_static(host, "integrationFamily")?),
        (
            "trustReadOnlyAnnotations",
            js.get_static(&options, "trustReadOnlyAnnotations")?,
        ),
        ("generation", current),
        ("authorizationFailure", failure),
    ])
}

pub(super) fn clear_tools<J: Js>(js: J, host: &J::Value, record_revision: bool) -> JsResult<J> {
    let disposers = js.elements(&js.get_static(host, "toolDisposers")?)?;
    if disposers.is_empty() {
        return Ok(js.undefined());
    }
    for dispose in disposers {
        js.invoke(&dispose, &js.undefined(), &[])?;
    }
    js.set_static(host, "toolDisposers", &js.array(&[])?)?;
    if record_revision {
        bump_revision(js, host)?;
    }
    Ok(js.undefined())
}

pub(super) fn bump_revision<J: Js>(js: J, host: &J::Value) -> JsResult<J> {
    let revision = js.numeric(&js.get_static(host, "catalogRevision")?).unwrap_or_default();
    if revision < 9_007_199_254_740_991.0 {
        js.set_static(host, "catalogRevision", &js.number(revision + 1.0))?;
    }
    let state = js.object()?;
    js.spread(&state, js.get_static(host, "currentState")?)?;
    js.set_static(&state, "catalogRevision", &js.get_static(host, "catalogRevision")?)?;
    let state = freeze(js, state)?;
    js.set_static(host, "currentState", &state)?;
    let options = js.get_static(host, "options")?;
    let observer = js.get_static(&options, "onStateChange")?;
    if js.nullish(&observer) {
        return Ok(js.undefined());
    }
    // Observers do not own state.
    if let Err(thrown) = js.invoke(&observer, &options, &[state]) {
        js.caught(thrown)?;
    }
    Ok(js.undefined())
}

fn individual<J: Js>(
    js: J,
    (hooks, owner): (&J::Value, &J::Value),
    prefix: &J::Value,
    selected: &J::Value,
) -> JsResult<J> {
    let mut seen = std::collections::HashSet::new();
    let mut definitions = Vec::new();
    for remote in js.elements(selected)? {
        let remote_name = js.get_static(&remote, "name")?;
        let name = if js.type_of(&remote_name) == crate::js_glue::Type::String {
            js.call_static(prefix, "concat", &[remote_name])?
        } else {
            prefix.clone()
        };
        let key = js.text(&name).unwrap_or_default();
        if !seen.insert(key.clone()) {
            let server = js
                .text(&text(js, &[js.get_static(owner, "serverName")?])?)
                .unwrap_or_default();
            return Err(js.error(
                "Error",
                &format!("MCP server '{server}' produced duplicate tool name '{key}'"),
            ));
        }
        let definition = bridge_remote_tool(js, hooks, [owner.clone(), name, remote])?;
        definitions.push(definition);
    }
    js.array(&definitions)
}
