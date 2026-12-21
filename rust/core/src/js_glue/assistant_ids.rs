use super::{Js, JsResult, Type, iterable};

pub(super) fn dispatch<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let operation = js.get_static(args, "0")?;
    let map = js.get_static(args, "1")?;
    let history = js.get_static(args, "2")?;
    if js.equal(&operation, &js.string("track")) {
        let state = js.record(&[("position", js.number(0.0))])?;
        js.call_static(&map, "set", &[history, state])?;
        return Ok(js.undefined());
    }
    if js.equal(&operation, &js.string("snapshot")) {
        return snapshot(js, &js.call_static(&map, "get", &[history])?);
    }
    append(
        js,
        [map, history, js.get_static(args, "3")?, js.get_static(args, "4")?],
        js.get_static(args, "5")?,
    )
}

pub(super) fn append<J: Js>(js: J, [map, history, entry, position]: [J::Value; 4], runtime: J::Value) -> JsResult<J> {
    let event = js.get_static(&entry, "event")?;
    if !js.equal(&js.get_static(&event, "kind")?, &js.string("assistant")) {
        return Ok(js.undefined());
    }
    let state = js.call_static(&map, "get", std::slice::from_ref(&history))?;
    if js.is_undefined(&state) {
        return Ok(js.undefined());
    }
    if let Err(error) = record(js, &state, &event, (&position, &runtime)) {
        js.caught(error)?;
        js.call_static(&map, "delete", &[history])?;
    }
    Ok(js.undefined())
}

fn record<J: Js>(
    js: J,
    state: &J::Value,
    event: &J::Value,
    (position, runtime): (&J::Value, &J::Value),
) -> JsResult<J, ()> {
    let content = js.get_static(&js.get_static(event, "message")?, "content")?;
    iterable::for_each(js, &content, |block| {
        if js.equal(&js.get_static(&block, "type")?, &js.string("tool-call")) {
            let index = assistant_index(js, state, runtime)?;
            let id = js.get_static(&block, "id")?;
            call(js, &index, (id, position), ("recordText", "record"))?;
        }
        Ok(())
    })?;
    js.set(state, "position", position)
}

fn assistant_index<J: Js>(js: J, state: &J::Value, runtime: &J::Value) -> JsResult<J> {
    let index = js.get_static(state, "index")?;
    if !js.nullish(&index) {
        return Ok(index);
    }
    let binding = js.invoke(runtime, &js.undefined(), &[])?;
    let index = js.construct(&js.get_static(&binding, "AssistantToolIdIndex")?, &[])?;
    js.set(state, "index", &index)?;
    Ok(index)
}

fn snapshot<J: Js>(js: J, state: &J::Value) -> JsResult<J> {
    if js.is_undefined(state) {
        return Ok(js.undefined());
    }
    let position = js.get_static(state, "position")?;
    let index = js.get_static(state, "index")?;
    js.function(move |[id, _, _]| {
        if js.type_of(&id) != Type::String || js.is_undefined(&index) {
            return Ok(js.boolean(false));
        }
        let answer = call(js, &index, (id, &position), ("hasTextAt", "hasAt"))?;
        Ok(js.boolean(js.equal(&answer, &js.boolean(true))))
    })
}

fn call<J: Js>(
    js: J,
    index: &J::Value,
    args: (J::Value, &J::Value),
    (packed, wide): (&'static str, &'static str),
) -> JsResult<J> {
    let (id, position) = args;
    let method = js.get_static(index, packed)?;
    if js.is_undefined(&method) {
        return js.call_static(index, wide, &[utf16(js, &id)?, position.clone()]);
    }
    let output = js.invoke(&method, index, &[id.clone(), position.clone()])?;
    if packed == "hasTextAt" && js.nullish(&output) {
        return js.call_static(index, wide, &[utf16(js, &id)?, position.clone()]);
    }
    Ok(output)
}

fn utf16<J: Js>(js: J, id: &J::Value) -> JsResult<J> {
    let length = js.get_static(id, "length")?;
    let output = js.new_instance("Uint16Array", std::slice::from_ref(&length))?;
    let mut position = 0_u32;
    while f64::from(position) < js.numeric(&length).unwrap_or_default() {
        let word = js.call_static(id, "charCodeAt", &[js.number(f64::from(position))])?;
        js.set(&output, &position.to_string(), &word)?;
        position += 1;
    }
    Ok(output)
}
