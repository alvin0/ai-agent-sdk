use super::session_config::{copy_defined, hook, set_defined};
use crate::composition::failover_plugin as plan;
use crate::js_glue::{Js, JsResult, Type, callback::callback_with, session::freeze};

pub(super) fn create<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let options = js.get(args, "0")?;
    let hooks = js.get(args, "1")?;
    let empty = js.equal(&js.get(&js.get(&options, "members")?, "length")?, &js.number(0.0));
    plan::check_members(empty).map_err(|text| js.error("TypeError", text))?;
    let routes = js.get(&options, "routes")?;
    let explicit = (!js.nullish(&routes)).then(|| array_from(js, routes)).transpose()?;
    let routes = plan::or_id(explicit, || js.array(&[js.get(&options, "id")?]))?;
    let routes = freeze(js, routes)?;
    let default = js.get(&options, "defaultModel")?;
    let default = if js.type_of(&default) == Type::String {
        let single = js.equal(&js.get(&routes, "length")?, &js.number(1.0));
        plan::check_default(single).map_err(|text| js.error("TypeError", text))?;
        freeze(
            js,
            js.record(&[
                ("provider", js.get(&routes, "0")?),
                ("id", js.get(&options, "defaultModel")?),
            ])?,
        )?
    } else {
        js.get(&options, "defaultModel")?
    };
    let members = freeze(js, array_from(js, js.get(&options, "members")?)?)?;
    let ids = member_ids(js, &members)?;
    let state = js.record(&[
        ("options", options.clone()),
        ("hooks", hooks.clone()),
        ("members", members),
        ("ids", ids),
    ])?;
    let setup = callback_with(js, &state, |js, state, args| {
        setup(js, &state, args.first().cloned().unwrap_or_else(|| js.undefined()))
    })?;
    let config = js.record(&[
        ("id", js.get(&options, "id")?),
        ("displayName", display(js, &options)?),
        ("family", js.string("failover")),
        ("routes", routes),
    ])?;
    set_defined(js, &config, "defaultModel", default)?;
    js.define(&config, "setup", &setup)?;
    hook(js, &hooks, "defineModelProviderPlugin", &[config])
}

fn member_ids<J: Js>(js: J, members: &J::Value) -> JsResult<J> {
    let identify = js.function(move |[member, index, _]| {
        let read = |target: &J::Value, key: &str| {
            let value = js.get(target, key)?;
            Ok::<_, J::Error>((!js.nullish(&value)).then_some(value))
        };
        let id = plan::first(
            read(&member, "id")?,
            || read(&member, "route"),
            || read(&js.get(&member, "plugin")?, "id"),
        )?;
        plan::or_id(id, || js.global_call("String", &[index]))
    })?;
    let ids = js.call(members, "map", &[identify])?;
    let unique = js.new_instance("Set", std::slice::from_ref(&ids))?;
    let distinct = js.equal(&js.get(&unique, "size")?, &js.get(&ids, "length")?);
    plan::check_ids(distinct).map_err(|text| js.error("TypeError", text))?;
    Ok(ids)
}

fn display<J: Js>(js: J, options: &J::Value) -> JsResult<J> {
    let name = js.get(options, "displayName")?;
    plan::or_id((!js.nullish(&name)).then_some(name), || js.get(options, "id"))
}

fn setup<J: Js>(js: J, state: &J::Value, registrar: J::Value) -> JsResult<J> {
    let cleanups = js.array(&[])?;
    let result = (|| {
        let ids = js.get(state, "ids")?;
        let data = js.record(&[
            ("registrar", registrar.clone()),
            ("cleanups", cleanups.clone()),
            ("ids", ids),
        ])?;
        let collect = callback_with(js, &data, |js, data, args| {
            let member = args.first().cloned().unwrap_or_else(|| js.undefined());
            let index = js.global_call("String", &[args.get(1).cloned().unwrap_or_else(|| js.undefined())])?;
            let id = js.get(&js.get(&data, "ids")?, &js.text(&index).unwrap_or_default())?;
            member_setup(js, &data, member, id)
        })?;
        let models = js.call(&js.get(state, "members")?, "map", &[collect])?;
        let options = js.get(state, "options")?;
        let config = js.record(&[("displayName", display(js, &options)?)])?;
        copy_defined(js, &config, &options, &["shouldFailover", "cooldownMs", "onFailover"])?;
        let adapter = hook(js, &js.get(state, "hooks")?, "withFailover", &[models, config])?;
        js.call(&registrar, "registerAdapter", &[adapter])
    })();
    if let Err(error) = result {
        let original = js.caught(error)?;
        if let Err(rollback) = run_cleanups(js, &cleanups) {
            js.caught(rollback)?;
        }
        return Err(js.throw(original));
    }
    callback_with(js, &cleanups, |js, cleanups, _| run_cleanups(js, &cleanups))
}

fn member_setup<J: Js>(js: J, data: &J::Value, member: J::Value, id: J::Value) -> JsResult<J> {
    let captured = js.array(&[])?;
    let registrar = private_registrar(js, js.get(data, "registrar")?, captured.clone())?;
    let cleanup = js.call(&js.get(&member, "plugin")?, "setup", &[registrar])?;
    if matches!(js.type_of(&cleanup), Type::Object | Type::Function)
        && js.type_of(&js.get(&cleanup, "then")?) == Type::Function
    {
        let later = js.call(&js.global_value("Promise")?, "resolve", &[cleanup])?;
        let clean = js.function(move |[value, _, _]| {
            if js.type_of(&value) == Type::Function {
                js.invoke(&value, &js.undefined(), &[])?;
            }
            Ok(js.undefined())
        })?;
        let result = js.call(&later, "then", &[clean])?;
        js.call(&result, "catch", &[js.function(move |_| Ok(js.undefined()))?])?;
        let id = member_id(js, &member)?;
        return Err(js.error("TypeError", &plan::asynchronous(&id)));
    }
    if js.type_of(&cleanup) == Type::Function {
        js.call(&js.get(data, "cleanups")?, "push", &[cleanup])?;
    }
    let declared = js.get(&js.get(&member, "plugin")?, "routes")?;
    let explicit = js.get(&member, "route")?;
    let route = plan::first(
        (!js.nullish(&explicit)).then_some(explicit),
        || {
            let route = js.opt_get(&declared, "0")?;
            Ok::<_, J::Error>((!js.nullish(&route)).then_some(route))
        },
        || {
            let first = js.get(&captured, "0")?;
            if js.nullish(&first) {
                return Ok(None);
            }
            js.get(&js.get(&first, "routes")?, "0").map(Some)
        },
    )?
    .unwrap_or_else(|| js.undefined());
    let registration = if js.is_undefined(&route) {
        js.undefined()
    } else {
        let target = route.clone();
        let matching = js.function(move |[entry, _, _]| {
            js.call(&js.get(&entry, "routes")?, "includes", std::slice::from_ref(&target))
        })?;
        js.call(&captured, "find", &[matching])?
    };
    if js.is_undefined(&registration) {
        let id = member_id(js, &member)?;
        let route = (!js.nullish(&route)).then(|| stringify(js, route)).transpose()?;
        return Err(js.error("TypeError", &plan::missing(&id, route.as_deref())));
    }
    let output = js.record(&[("adapter", js.get(&registration, "adapter")?), ("provider", route)])?;
    copy_defined(js, &output, &member, &["model"])?;
    js.define(&output, "id", &id)?;
    Ok(output)
}

fn private_registrar<J: Js>(js: J, registrar: J::Value, captured: J::Value) -> JsResult<J> {
    let logger = js.get(&registrar, "logger")?;
    let register = callback_with(js, &captured, |js, captured, args| {
        let routes = args.first().cloned().unwrap_or_else(|| js.undefined());
        let adapter = args.get(1).cloned().unwrap_or_else(|| js.undefined());
        let entry = js.record(&[("routes", freeze(js, array_from(js, routes)?)?), ("adapter", adapter)])?;
        js.call(&captured, "push", std::slice::from_ref(&entry))?;
        let data = js.record(&[("captured", captured), ("entry", entry.clone())])?;
        let remove = callback_with(js, &data, |js, data, _| {
            let captured = js.get(&data, "captured")?;
            let index = js.call(&captured, "indexOf", &[js.get(&data, "entry")?])?;
            if js.numeric(&index).is_some_and(|index| index >= 0.0) {
                js.call(&captured, "splice", &[index, js.number(1.0)])?;
            }
            Ok(js.undefined())
        })?;
        let replace = callback_with(js, &entry, |js, entry, args| {
            let routes = args.first().cloned().unwrap_or_else(|| js.undefined());
            js.set(&entry, "routes", &freeze(js, array_from(js, routes)?)?)?;
            Ok(js.undefined())
        })?;
        js.set(&remove, "replace", &replace)?;
        Ok(remove)
    })?;
    let middleware = callback_with(js, &registrar, |js, registrar, args| {
        js.call(
            &registrar,
            "use",
            &[args.first().cloned().unwrap_or_else(|| js.undefined())],
        )
    })?;
    js.record(&[("logger", logger), ("registerAdapter", register), ("use", middleware)])
}

fn run_cleanups<J: Js>(js: J, cleanups: &J::Value) -> JsResult<J> {
    let errors = plan::dispose(js.elements(cleanups)?, |cleanup| {
        js.invoke(&cleanup, &js.undefined(), &[])
            .map(|_| ())
            .map_err(|e| js.caught(e))
    })
    .into_iter()
    .collect::<Result<Vec<_>, _>>()?;
    match errors.as_slice() {
        [] => Ok(js.undefined()),
        [error] => Err(js.throw(error.clone())),
        _ => Err(js.throw(js.new_instance(
            "AggregateError",
            &[js.array(&errors)?, js.string("failover member cleanups failed")],
        )?)),
    }
}

fn array_from<J: Js>(js: J, source: J::Value) -> JsResult<J> {
    js.call(&js.global_value("Array")?, "from", &[source])
}

fn member_id<J: Js>(js: J, member: &J::Value) -> JsResult<J, String> {
    stringify(js, js.get(&js.get(member, "plugin")?, "id")?)
}

fn stringify<J: Js>(js: J, value: J::Value) -> JsResult<J, String> {
    let result = js.call(&js.global_value("JSON")?, "stringify", &[value])?;
    Ok(js.text(&result).unwrap_or_else(|| "undefined".to_owned()))
}
