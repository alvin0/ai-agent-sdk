//! NamedRegistryRoutes owns membership. Only identity and capability handles
//! live on the JS heap, so registration callbacks may reenter the same store.
use super::{Js, JsResult, Type};
use crate::js_glue::{callback::bind_shared, iterable};

pub(super) fn store<J: Js>(js: J, runtime: J::Value, retry: J::Value, state: J::Value) -> JsResult<J> {
    js.write_slot(
        &state,
        "registrations",
        &js.construct(&js.get_object_static(&js.global()?, "Map")?, &[])?,
    )?;
    js.write_slot(&state, "opaque", &js.undefined())?;
    js.write_slot(
        &state,
        "topology",
        &js.construct(&js.get_object_static(&runtime, "NamedRegistryRoutes")?, &[])?,
    )?;
    js.record_static(&[
        ("retry", retry),
        ("routes", state.clone()),
        ("get", bind_shared(js, "route-get", &state, get)?),
        ("has", bind_shared(js, "route-has", &state, has)?),
        ("set", bind_shared(js, "route-set", &state, set)?),
        ("delete", bind_shared(js, "route-delete", &state, delete)?),
        ("values", bind_shared(js, "route-values", &state, values)?),
        ("exchange", js.variadic(&state, exchange)?),
    ])
}

fn key<J: Js>(js: J, state: &J::Value, route: &J::Value, install: bool) -> JsResult<J> {
    let arg = std::slice::from_ref(route);
    if js.type_of(route) == Type::String {
        return js.call_static(state, "routeKey", arg);
    }
    let mut opaque = js.get_object_static(state, "opaque")?;
    if !js.is_undefined(&opaque) {
        let previous = js.call_static(&opaque, "get", arg)?;
        if !js.is_undefined(&previous) {
            return Ok(previous);
        }
    }
    if !install {
        return Ok(js.undefined());
    }
    let name = js.call_static(&js.get_object_static(state, "topology")?, "identity", &[])?;
    opaque = js.get_object_static(state, "opaque")?;
    if js.is_undefined(&opaque) {
        opaque = js.construct(&js.get_object_static(&js.global()?, "Map")?, &[])?;
        js.write_slot(state, "opaque", &opaque)?;
    }
    js.call_static(&opaque, "set", &[route.clone(), name.clone()])?;
    Ok(name)
}

fn lookup<J: Js>(js: J, state: &J::Value, route: &J::Value) -> JsResult<J> {
    let name = key(js, state, route, false)?;
    let id = if js.is_undefined(&name) { js.string("\0#") } else { name };
    js.call_static(&js.get_object_static(state, "topology")?, "get", &[id])
}

fn get<J: Js>(js: J, [state, route, _]: [J::Value; 3]) -> JsResult<J> {
    registered(js, &state, &route)
}

/// The registration of a route, read from its store state without a callback.
pub(in crate::js_glue) fn registered<J: Js>(js: J, state: &J::Value, route: &J::Value) -> JsResult<J> {
    if js.type_of(route) == Type::String {
        return js.call_static(state, "find", std::slice::from_ref(route));
    }
    let map = js.get_object_static(state, "registrations")?;
    let method = js.get_object_static(&map, "get")?;
    js.invoke(&method, &map, &[lookup(js, state, route)?])
}

fn has<J: Js>(js: J, [state, route, _]: [J::Value; 3]) -> JsResult<J> {
    Ok(js.boolean(!js.equal(&lookup(js, &state, &route)?, &js.number(0.0))))
}

fn set<J: Js>(js: J, [state, route, row]: [J::Value; 3]) -> JsResult<J> {
    let name = key(js, &state, &route, true)?;
    let slots = js.call_static(&js.get_object_static(&state, "topology")?, "set", &[name])?;
    let map = js.get_object_static(&state, "registrations")?;
    js.call_static(&map, "delete", &[js.get_object_static(&slots, "1")?])?;
    js.call_static(&map, "set", &[js.get_object_static(&slots, "0")?, row])?;
    Ok(js.undefined())
}

fn forget<J: Js>(js: J, state: &J::Value, route: J::Value) -> JsResult<J, ()> {
    let opaque = js.get_object_static(state, "opaque")?;
    if !js.is_undefined(&opaque) {
        js.call_static(&opaque, "delete", &[route])?;
    }
    Ok(())
}

fn delete<J: Js>(js: J, [state, route, _]: [J::Value; 3]) -> JsResult<J> {
    let name = key(js, &state, &route, false)?;
    if !js.is_undefined(&name) {
        let map = js.get_object_static(&state, "registrations")?;
        let method = js.get_object_static(&map, "delete")?;
        let slot = js.call_static(&js.get_object_static(&state, "topology")?, "remove", &[name])?;
        js.invoke(&method, &map, &[slot])?;
        if js.type_of(&route) != Type::String {
            forget(js, &state, route)?;
        }
    }
    Ok(js.undefined())
}

fn registration<J: Js>(js: J, [map, id, _]: [J::Value; 3]) -> JsResult<J> {
    let row = js.call_static(&map, "get", &[id])?;
    if js.is_undefined(&row) {
        return Err(js.error("Error", "Missing registry capability"));
    }
    Ok(row)
}

fn values<J: Js>(js: J, [state, _, _]: [J::Value; 3]) -> JsResult<J> {
    let array = js.get_object_static(&js.global()?, "Array")?;
    let from = js.get_object_static(&array, "from")?;
    let ids = js.call_static(&js.get_object_static(&state, "topology")?, "ordered", &[])?;
    let select = bind_shared(
        js,
        "route-registration",
        &js.get_object_static(&state, "registrations")?,
        registration,
    )?;
    js.invoke(&from, &array, &[ids, select])
}

fn provider<J: Js>(js: J, row: &J::Value) -> JsResult<J> {
    js.get_object_static(&js.get_object_static(row, "provider")?, "id")
}

fn exchange<J: Js>(js: J, state: J::Value, args: &[J::Value]) -> JsResult<J> {
    let [owned, rows, facts, ..] = args else {
        return Err(js.error("TypeError", "Missing exchange arguments"));
    };
    let previous = js.array(&[])?;
    iterable::for_each(js, owned, |route| {
        let push = js.get_object_static(&previous, "push")?;
        let name = key(js, &state, &route, false)?;
        js.invoke(
            &push,
            &previous,
            &[if js.is_undefined(&name) { js.string("") } else { name }],
        )?;
        Ok(())
    })?;
    let incoming = js.array(&[])?;
    iterable::for_each(js, rows, |row| {
        let push = js.get_object_static(&incoming, "push")?;
        js.invoke(&push, &incoming, &[key(js, &state, &provider(js, &row)?, true)?])?;
        Ok(())
    })?;
    let topology = js.get_object_static(&state, "topology")?;
    let method = js.get_object_static(&topology, "exchange")?;
    let packet = js.call_static(
        &js.get_object_static(&js.global()?, "JSON")?,
        "stringify",
        &[js.array(&[previous, incoming, facts.clone()])?],
    )?;
    let slots = js.invoke(&method, &topology, &[packet])?;
    if js.truthy(&js.get_object_static(&slots, "0")?) {
        return js.get_object_static(&slots, "0");
    }
    let map = js.get_object_static(&state, "registrations")?;
    let mut cursor = 0_u32;
    let mut next = || {
        cursor += 1;
        js.get(&slots, &cursor.to_string())
    };
    iterable::for_each(js, owned, |route| {
        js.call_static(&map, "delete", &[next()?])?;
        if js.type_of(&route) != Type::String
            && !js.truthy(&js.call_static(&state, "contains", &[rows.clone(), route.clone()])?)
        {
            forget(js, &state, route)?;
        }
        Ok(())
    })?;
    js.call_static(owned, "clear", &[])?;
    iterable::for_each(js, rows, |row| {
        let id = next()?;
        js.call_static(&map, "delete", &[next()?])?;
        js.call_static(&map, "set", &[id, row.clone()])?;
        let add = js.get_object_static(owned, "add")?;
        js.invoke(&add, owned, &[provider(js, &row)?])?;
        Ok(())
    })?;
    Ok(js.number(0.0))
}
