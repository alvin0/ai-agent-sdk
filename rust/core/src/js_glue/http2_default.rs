use super::{Js, JsResult, Type, callback::callback_with, promise::promise};
use std::slice::from_ref;

pub(super) fn dispatch<J: Js>(js: J, method: &str, args: &J::Value, hooks: &J::Value) -> JsResult<J> {
    let first = js.get(args, "0")?;
    match method {
        "http2Default" => default_fetch(js, &first, hooks),
        "http2DefaultOptions" => {
            if !js.is_undefined(&js.get(&first, "fetch")?) {
                return Ok(first);
            }
            let env = js.call(hooks, "environment", &[])?;
            let fetch = default_fetch(js, &env, hooks)?;
            if js.is_undefined(&fetch) {
                return Ok(first);
            }
            let result = js.object()?;
            js.spread(&result, first)?;
            js.set(&result, "fetch", &fetch)?;
            Ok(result)
        }
        "http2Builtin" => Ok(js.boolean(builtin(js, &first)?)),
        "http2FetchReplaced" => {
            let loaded = js.get(args, "1")?;
            let changed = if js.is_undefined(&loaded) {
                replaced(js, &first, hooks)?
            } else {
                !js.equal(&first, &js.get(&loaded, "fetch")?) || !js.truthy(&js.get(&loaded, "builtin")?)
            };
            Ok(js.boolean(changed))
        }
        _ => Ok(js.boolean(custom_dispatcher(js, &first)?)),
    }
}

fn default_fetch<J: Js>(js: J, env: &J::Value, hooks: &J::Value) -> JsResult<J> {
    for key in [
        "HTTPS_PROXY",
        "https_proxy",
        "HTTP_PROXY",
        "http_proxy",
        "ALL_PROXY",
        "all_proxy",
    ] {
        let value = js.get(env, key)?;
        let value = if js.nullish(&value) { js.string("") } else { value };
        if js.truthy(&js.call(&value, "trim", &[])?) {
            return Ok(js.undefined());
        }
    }
    let state = js.get(hooks, "state")?;
    let mut transport = js.get(&state, "transport")?;
    if js.nullish(&transport) {
        let fallback = callback_with(js, hooks, |js, hooks, args| call_platform(js, hooks, args))?;
        transport = js.call(hooks, "createNodeHttp2Fetch", &[js.record(&[("fallback", fallback)])?])?;
        js.set(&state, "transport", &transport)?;
    }
    let routed = js.get(&state, "routed")?;
    if !js.nullish(&routed) {
        return Ok(routed);
    }
    let data = js.array(&[hooks.clone(), transport])?;
    let routed = callback_with(js, &data, |js, data, args| {
        let args = fetch_args(js, args);
        promise(js, |scope| async move {
            let hooks = js.get(&data, "0")?;
            let platform = platform(js, &hooks)?;
            let fetch = if replaced(js, &platform, &hooks)? || custom_dispatcher(js, &js.global_value("globalThis")?)? {
                platform
            } else {
                js.get(&data, "1")?
            };
            scope.wait_result(js.invoke(&fetch, &js.undefined(), &args)).await
        })
    })?;
    js.set(&state, "routed", &routed)?;
    Ok(routed)
}

fn call_platform<J: Js>(js: J, hooks: J::Value, args: &[J::Value]) -> JsResult<J> {
    let args = fetch_args(js, args);
    promise(js, |scope| async move {
        let platform = platform(js, &hooks)?;
        scope.wait_result(js.invoke(&platform, &js.undefined(), &args)).await
    })
}

fn fetch_args<J: Js>(js: J, args: &[J::Value]) -> [J::Value; 2] {
    std::array::from_fn(|index| args.get(index).cloned().unwrap_or_else(|| js.undefined()))
}

fn platform<J: Js>(js: J, hooks: &J::Value) -> JsResult<J> {
    let current = js.global_value("fetch")?;
    if js.equal(&current, &js.get(&js.get(hooks, "state")?, "routed")?) {
        js.get(hooks, "loadedFetch")
    } else {
        Ok(current)
    }
}

fn replaced<J: Js>(js: J, current: &J::Value, hooks: &J::Value) -> JsResult<J, bool> {
    let loaded = js.get(hooks, "loadedFetch")?;
    Ok(!js.equal(current, &loaded) || !builtin(js, &loaded)?)
}

fn builtin<J: Js>(js: J, value: &J::Value) -> JsResult<J, bool> {
    if js.type_of(value) != Type::Function {
        return Ok(false);
    }
    let prototype = js.get(&js.global_value("Function")?, "prototype")?;
    let stringify = js.get(&prototype, "toString")?;
    let source = match js.invoke(&stringify, value, &[]) {
        Ok(source) => source,
        Err(error) => {
            js.caught(error)?;
            return Ok(false);
        }
    };
    let node = js.truthy(&js.call(&source, "startsWith", &[js.string("function fetch(input, init")])?)
        && js.truthy(&js.call(&source, "includes", &[js.string("undici")])?);
    if node {
        return Ok(true);
    }
    let regex = js.new_instance(
        "RegExp",
        &[js.string(r"^function fetch\(\) \{\s*\[native code\]\s*\}$")],
    )?;
    Ok(js.truthy(&js.call(&regex, "test", &[source])?))
}

fn custom_dispatcher<J: Js>(js: J, scope: &J::Value) -> JsResult<J, bool> {
    let symbol = js.global_value("Symbol")?;
    let reflect = js.global_value("Reflect")?;
    for key in ["undici.globalDispatcher.2", "undici.globalDispatcher.1"] {
        let key = js.call(&symbol, "for", &[js.string(key)])?;
        let dispatcher = js.call(&reflect, "get", &[scope.clone(), key])?;
        if js.type_of(&dispatcher) != Type::Object {
            continue;
        }
        let name = js.opt_get(&js.get(&dispatcher, "constructor")?, "name")?;
        if !js.equal(&name, &js.string("Dispatcher1Wrapper"))
            && (!js.equal(&name, &js.string("Agent")) || routing_options(js, &dispatcher)?)
        {
            return Ok(true);
        }
    }
    Ok(false)
}

fn routing_options<J: Js>(js: J, dispatcher: &J::Value) -> JsResult<J, bool> {
    let object = js.global_value("Object")?;
    let symbols = js.call(&object, "getOwnPropertySymbols", from_ref(dispatcher))?;
    for key in js.elements(&symbols)? {
        if !js.equal(&js.get(&key, "description")?, &js.string("options")) {
            continue;
        }
        let options = js.call(&js.global_value("Reflect")?, "get", &[dispatcher.clone(), key])?;
        if js.type_of(&options) != Type::Object {
            break;
        }
        for field in ["connect", "interceptors", "factory"] {
            if !js.nullish(&js.get(&options, field)?) {
                return Ok(true);
            }
        }
        break;
    }
    Ok(false)
}
