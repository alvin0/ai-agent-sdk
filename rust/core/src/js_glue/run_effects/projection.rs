//! Resolve live setup values alongside the existing portable decisions.
use super::{Js, JsResult, live};

// This is the constructor only. No registration, lookup or mutation is
// performed here. Keep retry defaults shared until the admission packet changes.
pub(super) fn registry<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let at = |k| js.get_static(args, k);
    let host = at("1")?;
    let hooks = at("2")?;
    let get = |k| js.get_static(&host, k);
    let plan = registry_plan(js, &host, args)?;
    let read = |k| js.get_static(&plan, k);
    let store = js.construct(&get("RouteStore")?, &[get("runtime")?, read("retry")?])?;
    let defaults = match js.text(&read("defaults")?).as_deref() {
        Some("empty") => js.freeze_object(get("empty")?)?,
        mode => live::invoke(
            js,
            (&get("performWire")?, &hooks),
            "validateRuntimeDefaults",
            &[if mode == Some("supplied") {
                get("supplied")?
            } else {
                get("empty")?
            }],
        )?,
    };
    let resource = read("resource")?;
    let identity = if js.truthy(&resource) {
        js.freeze_object(js.record_static(&[
            ("sdkName", js.get_static(&resource, "sdkName")?),
            ("sdkVersion", js.get_static(&hooks, "SDK_VERSION")?),
            ("runtime", js.get_static(&resource, "runtime")?),
        ])?)?
    } else {
        live::invoke(js, (&get("performWire")?, &hooks), "deepFreeze", &[get("identity")?])?
    };
    let routes = js.construct(&js.get_static(&hooks, "RegistryRoutes")?, std::slice::from_ref(&store))?;
    let middleware = js.array(&[])?;
    let state = js.record_static(&[
        ("hooks", hooks),
        ("routes", routes),
        ("middleware", middleware.clone()),
        ("maxCatalogModels", read("maxCatalogModels")?),
        ("maxCatalogBytes", read("maxCatalogBytes")?),
        ("observation", get("observation")?),
        ("defaults", defaults),
        ("observationResource", identity),
    ])?;
    let ports = js.record_static(&[
        ("state", state.clone()),
        ("routes", js.get_static(&store, "routes")?),
        ("store", store),
        ("middleware", middleware),
        ("dispatch", read("dispatch")?),
        ("inherits", js.get_static(&get("memo")?, "inherits")?),
        (
            "adapter",
            js.entry("registry-live-adapter", |js, args| lookup(js, args, false))?,
        ),
        (
            "transport",
            js.entry("registry-live-transport", |js, args| lookup(js, args, true))?,
        ),
    ])?;
    js.call_static(&get("registries")?, "set", &[get("owner")?, ports])?;
    Ok(state)
}

fn registry_plan<J: Js>(js: J, host: &J::Value, args: &J::Value) -> JsResult<J> {
    let get = |k| js.get_static(host, k);
    let memo = get("memo")?;
    let packet = js.string(&crate::runtime::registry::admission(
        &js.text(&js.get_static(args, "3")?).unwrap_or_default(),
    ));
    let plan = if js.equal(&js.get_static(&memo, "packet")?, &packet) {
        js.get_static(&memo, "plan")?
    } else {
        let plan = js.parse(packet.clone())?;
        let error = js.get_static(&plan, "error")?;
        if js.truthy(&error) {
            return Err(js.throw(live::invoke(js, (&get("performWire")?, host), "hostError", &[error])?));
        }
        let retry = js.get_static(&plan, "retry")?;
        js.freeze_object(js.get_static(&retry, "retryableCodes")?)?;
        js.freeze_object(retry)?;
        let names = js.array(&crate::runtime::registry::INHERITED.map(|name| js.string(name)))?;
        js.set_static(&memo, "inherits", &js.call_static(host, "inherits", &[names])?)?;
        js.set_static(&memo, "plan", &plan)?;
        js.set_static(&memo, "packet", &packet)?;
        plan
    };
    Ok(plan)
}

// Re-read live middleware and adapter members on each lookup. An adapter can
// invalidate the fast path without replacing its registry entry.
fn lookup<J: Js>(js: J, [ports, provider, class]: [J::Value; 3], transport: bool) -> JsResult<J> {
    let none = js.undefined();
    if js.nullish(&ports) {
        return Ok(none);
    }
    let [dispatch, middleware, routes] = js.read_slots(&ports, ["dispatch", "middleware", "routes"])?;
    if !js.truthy(&dispatch) || js.numeric(&js.get_static(&middleware, "length")?) != Some(0.0) {
        return Ok(none);
    }
    // run-engine-registry.ts:55
    let registration = crate::js_glue::host_helpers::routes::registered(js, &routes, &provider)?;
    if !js.truthy(&registration) || !js.is_undefined(&js.get_static(&registration, "pluginId")?) {
        return Ok(none);
    }
    if transport {
        return transport_port(js, ports, registration);
    }
    let adapter = js.get_static(&registration, "adapter")?;
    let prototype = js.get_static(&class, "prototype")?;
    let plain = js.call_static(&ports, "inherits", &[adapter.clone(), prototype])?;
    Ok(if js.truthy(&plain) { adapter } else { none })
}
fn transport_port<J: Js>(js: J, ports: J::Value, registration: J::Value) -> JsResult<J> {
    let object = js.get_static(&js.global()?, "Object")?;
    let get_proto = js.get_static(&object, "getPrototypeOf")?;
    // run-engine-registry.ts:73
    let prototype = js
        .invoke(&get_proto, &object, &[js.get_static(&registration, "adapter")?])
        .or_else(|e| js.member_failure(&get_proto, "Object.getPrototypeOf", e))?;
    let symbol = js.get_static(&js.global()?, "Symbol")?;
    let get_marker = js.get_static(&symbol, "for")?;
    // run-engine-registry.ts:74
    let marker = js
        .invoke(
            &get_marker,
            &symbol,
            &[js.string(crate::runtime::registry::PACKET_MARKER)],
        )
        .or_else(|e| js.member_failure(&get_marker, "Symbol.for", e))?;
    if !js.truthy(&prototype) {
        return Ok(js.undefined());
    }
    // run-engine-registry.ts:75
    let descriptor = js.call_labeled(
        &js.get_static(&js.global()?, "Object")?,
        ("getOwnPropertyDescriptor", "Object.getOwnPropertyDescriptor"),
        &[prototype, marker],
    )?;
    if !js.equal(&js.opt_get_static(&descriptor, "value")?, &js.boolean(true)) {
        return Ok(js.undefined());
    }
    js.record_static(&[
        ("registration", registration),
        ("state", js.get_static(&ports, "state")?),
        ("store", js.get_static(&ports, "store")?),
    ])
}
