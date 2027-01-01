//! A port keeps live capabilities in an execution-local JS record. Never
//! retain them in cached Rust entries or cross a turn with a generation.
use super::*;

fn source<J: Js>(js: J, cap: &J::Value, name: J::Value) -> JsResult<J, (J::Value, J::Value)> {
    if js.is_undefined(&name) {
        return Ok((js.undefined(), js.undefined()));
    }
    match js.call_static(cap, "sourceGeneration", &[name]) {
        Ok(value) => Ok((value, js.undefined())),
        Err(error) => Ok((
            js.undefined(),
            js.call_static(cap, "rememberError", &[js.caught(error)?])?,
        )),
    }
}

fn generation<J: Js>(js: J, [cap, name, _]: [J::Value; 3]) -> JsResult<J> {
    let (value, error) = source(js, &cap, name)?;
    let out = js.object()?;
    optional(js, &out, "generation", value)?;
    optional(js, &out, "authorityError", error)?;
    if let Some(closed) = attachment::stopped(js, &cap)? {
        js.set_static(&out, "closed", &js.string(closed.label()))?;
        optional(
            js,
            &out,
            "fault",
            js.get_static(&js.get_static(&cap, "state")?, "deaf")?,
        )?;
    }
    Ok(out)
}

fn member<J: Js>(js: J, key: &'static str) -> JsResult<J, (J::Value, J::Value)> {
    let json = live(js, "JSON")?;
    let function = js.get_static(&json, key)?;
    Ok((json, function))
}

fn stamp<J: Js>(js: J, publication: &J::Value) -> JsResult<J> {
    if js.is_undefined(publication) {
        return Ok(js.undefined());
    }
    let (json, stringify) = member(js, "stringify")?;
    js.invoke(&stringify, &json, &[js.call_static(publication, "stamp", &[])?])
}

fn arguments<J: Js>(js: J, state: &J::Value, args: J::Value) -> JsResult<J> {
    let fields = crate::run_engine::program::arguments::limits().map(|(key, max)| (key, js.number(f64::from(max))));
    match js.call_static(state, "snapshotJsonValue", &[args, js.record_static(&fields)?]) {
        Ok(snapshot) => Ok(snapshot),
        Err(error) => {
            js.caught(error)?;
            Ok(js.undefined())
        }
    }
}

fn request<J: Js>(js: J, state: &J::Value, name: &J::Value, params: &J::Value) -> JsResult<J> {
    let read = |k| js.get_object_static(state, k);
    let [cap, publication] = js.read_slots(state, ["capabilities", "publication"])?;
    let observation = js.opt_get_static(&publication, "observation")?;
    let args = js.get_object_static(params, "args")?;
    let (generation, error) = source(js, &cap, name.clone())?;
    let (json, stringify) = member(js, "stringify")?;
    // Keep absent source fields omitted, including for instrumented JSON.
    let input = js.record_static(&[("name", name.clone())])?;
    optional(js, &input, "generation", generation.clone())?;
    optional(js, &input, "authorityError", error)?;
    let value = arguments(js, state, args)?;
    let arguments = js.record_static(&[("kind", js.string("json")), ("facts", js.number(0.0)), ("value", value)])?;
    js.extend(&input, &[("arguments", arguments.clone())])?;
    let retain = js.opt_get_static(&js.get_object_static(params, "options")?, "retain")?;
    js.extend(&input, &[("retain", js.boolean(js.equal(&retain, &js.boolean(true))))])?;
    let request = js.invoke(&stringify, &json, &[input])?;
    let clock = stamp(js, &publication)?;
    // The clock and serialization may have changed the live JSON methods.
    let plain = js.is_undefined(&observation)
        && !js.is_undefined(&generation)
        && js.equal(&member(js, "parse")?.1, &read("parse")?)
        && js.equal(&member(js, "stringify")?.1, &read("stringify")?)
        && !js.has(&js.get_static(&live(js, "Object")?, "prototype")?, "toJSON")?
        && js.truthy(&js.call_static(
            &cap,
            "plainArguments",
            &[name.clone(), js.get_object_static(&generation, "tool")?],
        )?);
    let request = if plain {
        // Slice in the host to keep unpaired UTF-16 code units intact.
        js.call_static(state, "plain", &[request])?
    } else {
        request
    };
    // Only the request and clock change per child. The host captures the
    // binding, capability handles and observation callbacks when opening.
    js.call_static(state, "startChild", &[name.clone(), request, clock])
}

fn admit<J: Js>(js: J, state: &J::Value, name: &J::Value, params: &J::Value) -> JsResult<J> {
    let cap = js.get_object_static(state, "capabilities")?;
    let ended = attachment::stopped(js, &cap)?;
    let pending = ended.is_none() && js.truthy(&js.get_static(&js.get_static(&cap, "state")?, "calling")?);
    let Some(refusal) = crate::run_engine::program::Closed::call_refusal(ended, pending) else {
        let reply = request(js, state, name, params)?;
        crate::js_glue::engine_handles::borrow_child(js, state)?;
        // A child can end inside this call. The program has its reply only
        // when the promise settles, and until then it may not call again.
        let settled = js.get_object_static(state, "settled")?;
        let calling = js.call_static(&reply, "then", &[settled.clone(), settled])?;
        js.set_static(&js.get_static(&cap, "state")?, "calling", &calling)?;
        return Ok(reply);
    };
    js.call_static(&live(js, "Promise")?, "resolve", &[refused(js, refusal)?])
}

fn settled<J: Js>(js: J, [state, _, _]: [J::Value; 3]) -> JsResult<J> {
    let cap = js.get_object_static(&state, "capabilities")?;
    js.set_static(&js.get_static(&cap, "state")?, "calling", &js.undefined())?;
    crate::js_glue::engine_handles::return_child(js, &state)?;
    Ok(js.undefined())
}

fn refused<J: Js>(js: J, (code, message): (&str, &str)) -> JsResult<J> {
    js.record_static(&[
        ("ok", js.boolean(false)),
        ("code", js.string(code)),
        ("message", js.string(message)),
    ])
}

pub(super) fn start<J: Js>(js: J, [state, name, params]: [J::Value; 3]) -> JsResult<J> {
    admit(js, &state, &name, &params).or_else(|e| js.call_static(&live(js, "Promise")?, "reject", &[js.caught(e)?]))
}

// A retained handle is always a nonempty string. In JS a non-string key
// cannot identify one. Send the empty key to the same lookup and release rules.
fn handle_key<J: Js>(js: J, handle: J::Value) -> J::Value {
    if js.type_of(&handle) == Type::String {
        handle
    } else {
        js.string("")
    }
}

pub(super) fn load<J: Js>(js: J, [state, handle, _]: [J::Value; 3]) -> JsResult<J> {
    let cap = js.get_object_static(&state, "capabilities")?;
    if attachment::stopped(js, &cap)?.is_some() {
        let answer = refused(js, crate::run_engine::program::NOTHING_RETAINED)?;
        return js.call_static(&state, "freezePacket", &[answer]);
    }
    let retained = js.get_object_static(&cap, "retained")?;
    let name = js.call_static(&retained, "get", std::slice::from_ref(&handle))?;
    let (source, error) = source(js, &cap, name)?;
    let (json, parse) = member(js, "parse")?;
    let binding = js.get_object_static(&state, "binding")?;
    let load = js.get_static(&binding, "loadProgramResult")?;
    let (codec, stringify) = member(js, "stringify")?;
    let value = js.record_static(&[
        ("handle", handle_key(js, handle)),
        ("source", source),
        ("authorityError", error.clone()),
        ("at", js.call_static(&live(js, "Date")?, "now", &[])?),
    ])?;
    let request = js.invoke(&stringify, &codec, &[value])?;
    let raw = js.invoke(&load, &binding, &[js.get_object_static(&state, "id")?, request])?;
    let result = js.invoke(&parse, &json, &[raw])?;
    if !js.is_undefined(&error) {
        return Err(js.throw(js.call_static(&cap, "error", &[error])?));
    }
    js.call_static(&state, "freezePacket", &[result])
}

pub(super) fn release<J: Js>(js: J, [state, handle, _]: [J::Value; 3]) -> JsResult<J> {
    if attachment::stopped(js, &js.get_object_static(&state, "capabilities")?)?.is_some() {
        return Ok(js.boolean(false));
    }
    let binding = js.get_object_static(&state, "binding")?;
    let released = js.call_static(
        &binding,
        "releaseProgramResult",
        &[js.get_object_static(&state, "id")?, handle_key(js, handle.clone())],
    )?;
    if js.truthy(&released) {
        let cap = js.get_object_static(&state, "capabilities")?;
        js.call_static(&js.get_object_static(&cap, "retained")?, "delete", &[handle])?;
    }
    Ok(released)
}

fn wait<J: Js>(js: J, [state, waiting, _]: [J::Value; 3]) -> JsResult<J> {
    let start = js.truthy(&waiting);
    let count = js.numeric(&js.get_object_static(&state, "active")?).unwrap_or_default();
    let active = count + if start { 1. } else { -1. };
    js.set_static(&state, "active", &js.number(active))?;
    if active == if start { 1. } else { 0. } {
        js.call_static(&state, "notify", &[waiting])?;
    }
    Ok(js.undefined())
}

pub(super) fn open<J: Js>(js: J, [state, _, _]: [J::Value; 3]) -> JsResult<J> {
    let cap = js.get_object_static(&state, "capabilities")?;
    let observe = bind_shared(js, "program-wait", &state, wait)?;
    js.set_static(&state, "observeWait", &observe)?;
    js.set_static(&state, "settled", &bind_shared(js, "program-settled", &state, settled)?)?;
    js.set_static(
        &state,
        "generation",
        &bind_shared(js, "program-generation", &cap, generation)?,
    )?;
    js.call_static(&cap, "observe", &[observe])?;
    Ok(js.undefined())
}
