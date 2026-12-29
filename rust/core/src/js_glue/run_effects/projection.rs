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
        ("store", store),
        ("middleware", middleware),
        ("dispatch", read("dispatch")?),
        ("inherits", js.get_static(&get("memo")?, "inherits")?),
        ("marker", js.string(crate::runtime::registry::PACKET_MARKER)),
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
