use super::{Js, JsResult, program_grant::symbol_get};
use crate::js_glue::{Type, callback::bind_callback};
use crate::tool::grant::access::{self, CatalogKind, ProgramExposure, expand};

pub(super) fn dispatch<J: Js>(js: J, args: &J::Value, hooks: J::Value) -> JsResult<J> {
    let first = js.get(args, "1")?;
    let second = js.get(args, "2")?;
    match js.text(&js.get(args, "0")?).as_deref() {
        Some("nativeAllow") => native_allow(js, first, &second),
        Some("nativeGrants") => {
            let iterator = super::sync_iterator(js, &first)?;
            let next = js.get(&iterator, "next")?;
            loop {
                let entry = js.invoke(&next, &iterator, &[])?;
                if js.truthy(&js.get(&entry, "done")?) {
                    return Ok(js.undefined());
                }
                let grant = js.get(&entry, "value")?;
                let result = js
                    .get(&grant, "allow")
                    .and_then(|allow| native_allow(js, allow, &second));
                if let Err(error) = result {
                    let error = js.caught(error)?;
                    super::close_iterator(js, &iterator);
                    return Err(js.throw(error));
                }
            }
        }
        Some("schemas") => schemas(js, first, second, &hooks),
        Some("catalog") => catalog(js, first, second, (js.get(args, "3")?, hooks)),
        Some("names") => {
            let snapshot = js.invoke(&first, &js.undefined(), &[])?;
            js.call(&snapshot, "names", &[])
        }
        Some("liveSchemas") => {
            let snapshot = js.invoke(&first, &js.undefined(), &[forced_name(js, &second)?])?;
            js.call(&snapshot, "schemas", &[])
        }
        _ => Err(js.error("TypeError", "Unknown program exposure operation")),
    }
}

fn native_allow<J: Js>(js: J, allow: J::Value, native: &J::Value) -> JsResult<J> {
    let contains = bind_callback(js, &allow, move |[allow, tool, _]| {
        if js.nullish(&allow) {
            Ok(js.undefined())
        } else {
            js.call(&allow, "includes", &[js.get(&tool, "name")?])
        }
    })?;
    let child = js.call(native, "find", &[contains])?;
    if let Err((before, after)) = access::check_native(js.truthy(&child)) {
        let message = js.call(
            &js.string(before),
            "concat",
            &[js.get(&child, "name")?, js.string(after)],
        )?;
        return Err(js.throw(js.new_instance("TypeError", &[message])?));
    }
    Ok(js.undefined())
}

fn schemas<J: Js>(js: J, catalog: J::Value, choice: J::Value, hooks: &J::Value) -> JsResult<J> {
    if js.is_instance(&catalog, &js.get(hooks, "LiveProgramCatalog")?)? {
        return js.call(&catalog, "schemas", &[choice]);
    }
    let schemas = js.opt_call(&catalog, "schemas", &[])?;
    if js.nullish(&schemas) {
        js.array(&[])
    } else {
        Ok(schemas)
    }
}

fn forced_name<J: Js>(js: J, choice: &J::Value) -> JsResult<J> {
    if matches!(js.type_of(choice), Type::Object | Type::Null) && js.equal(&js.get(choice, "type")?, &js.string("tool"))
    {
        return js.get(choice, "name");
    }
    Ok(js.undefined())
}

fn catalog<J: Js>(js: J, catalog: J::Value, grants: J::Value, (choice, hooks): (J::Value, J::Value)) -> JsResult<J> {
    let grants = if js.is_undefined(&grants) {
        js.array(&[])?
    } else {
        grants
    };
    let exposed = js.function(move |[grant, _, _]| {
        let value = js.get(&grant, "exposure")?;
        Ok(js.boolean(
            js.text(&value)
                .as_deref()
                .and_then(ProgramExposure::parse)
                .is_some_and(ProgramExposure::hides),
        ))
    })?;
    let hidden_key = js.get(&hooks, "inheritedHidden")?;
    let hidden_scope = bind_callback(js, &hidden_key, move |[key, grant, _]| {
        let inherited = symbol_get(js, &grant, &key)?;
        let inherited = js
            .truthy(&inherited)
            .then(|| js.record(&[("allow", inherited)]))
            .transpose()?;
        Ok(expand::hidden(inherited, || grant))
    })?;
    let selected = js.call(&grants, "filter", &[exposed])?;
    let scopes = js.call(&selected, "map", &[hidden_scope])?;
    let present = js.truthy(&catalog);
    let filtered = present && js.truthy(&js.get(&scopes, "length")?);
    let projection = access::catalog(present, filtered, || -> JsResult<J, _> {
        let tool_name = js.function(move |[grant, _, _]| js.get(&grant, "tool"))?;
        let programs = js.new_instance("Set", &[js.call(&grants, "map", &[tool_name])?])?;
        let forced = forced_name(js, &choice)?;
        let data = js.record(&[
            ("catalog", catalog.clone()),
            ("scopes", scopes.clone()),
            ("programs", programs),
            ("hooks", hooks.clone()),
        ])?;
        Ok(((data, forced), has_sources(js, &scopes, &hooks)?))
    })?;
    let Some(((data, forced), kind)) = projection else {
        return Ok(catalog);
    };
    if kind == CatalogKind::Snapshot {
        return snapshot(js, &data, forced);
    }
    let has = bind_callback(js, &data, move |[data, name, _]| contains(js, &data, name))?;
    let hidden = js.record(&[("has", has)])?;
    validate_choice(js, forced, &hidden)?;
    let callback = bind_callback(js, &data, move |[data, forced, _]| snapshot(js, &data, forced))?;
    js.construct(&js.get(&hooks, "LiveProgramCatalog")?, &[catalog, hidden, callback])
}

fn has_sources<J: Js>(js: J, scopes: &J::Value, hooks: &J::Value) -> JsResult<J, bool> {
    let key = js.get(hooks, "grantConstraints")?;
    let scope = bind_callback(js, &key, move |[key, scope, _]| {
        let allow = js.get(&scope, "allow")?;
        let constraints = symbol_get(js, &scope, &key)?;
        let constraints = if js.nullish(&constraints) {
            js.array(&[])?
        } else {
            js.call(&js.global_value("Array")?, "from", &[constraints])?
        };
        js.call(&constraints, "unshift", &[allow])?;
        let any_source = js.function(move |[entries, _, _]| {
            let check = js.function(move |[entry, _, _]| Ok(js.boolean(js.type_of(&entry) != Type::String)))?;
            js.call(&entries, "some", &[check])
        })?;
        js.call(&constraints, "some", &[any_source])
    })?;
    Ok(js.truthy(&js.call(scopes, "some", &[scope])?))
}

fn resolve<J: Js>(js: J, state: &J::Value, scope: J::Value, name: J::Value) -> JsResult<J> {
    let hooks = js.get(state, "hooks")?;
    js.call(
        &hooks,
        "resolveGrant",
        &[scope, js.get(state, "catalog")?, js.get(state, "programs")?, name],
    )
}

fn contains<J: Js>(js: J, state: &J::Value, name: J::Value) -> JsResult<J> {
    let input = js.record(&[("state", state.clone()), ("name", name)])?;
    let check = bind_callback(js, &input, move |[input, scope, _]| {
        let name = js.get(&input, "name")?;
        let grant = resolve(js, &js.get(&input, "state")?, scope, name.clone())?;
        js.call(&grant, "has", &[name])
    })?;
    js.call(&js.get(state, "scopes")?, "some", &[check])
}

fn snapshot<J: Js>(js: J, state: &J::Value, forced: J::Value) -> JsResult<J> {
    let hidden = js.new_instance("Set", &[])?;
    for scope in js.elements(&js.get(state, "scopes")?)? {
        let grant = resolve(js, state, scope, js.undefined())?;
        let names = js.call(&grant, "keys", &[])?;
        let names = js.call(&js.global_value("Array")?, "from", &[names])?;
        for name in js.elements(&names)? {
            js.call(&hidden, "add", &[name])?;
        }
    }
    validate_choice(js, forced, &hidden)?;
    let constructor = js.get(&js.get(state, "hooks")?, "FilteredCatalog")?;
    js.construct(&constructor, &[js.get(state, "catalog")?, js.undefined(), hidden])
}

fn validate_choice<J: Js>(js: J, forced: J::Value, hidden: &J::Value) -> JsResult<J, ()> {
    let excluded = js.truthy(&forced) && js.truthy(&js.call(hidden, "has", std::slice::from_ref(&forced))?);
    if let Err((before, after)) = access::check_choice(excluded) {
        let message = js.call(&js.string(before), "concat", &[forced, js.string(after)])?;
        return Err(js.throw(js.new_instance("TypeError", &[message])?));
    }
    Ok(())
}
