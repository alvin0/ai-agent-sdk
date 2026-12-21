//! Program context sections for one turn: one per granted program, plus tombstones for program
//! sections already in history so their producers stay known.

use super::super::{Js, JsResult, callback::bind_callback};

fn hook<J: Js>(js: J, hooks: &J::Value, name: &str, args: &[J::Value]) -> JsResult<J> {
    js.invoke(&js.get(hooks, name)?, &js.undefined(), args)
}

/// `turnProgramSections(options, grants)`.
pub(super) fn sections<J: Js>(js: J, hooks: &J::Value, options: J::Value, grants: J::Value) -> JsResult<J> {
    let keys = if js.nullish(&grants) {
        js.undefined()
    } else {
        js.call(&grants, "keys", &[])?
    };
    let names = js.new_instance("Set", &[keys])?;
    let state = js.record(&[("hooks", hooks.clone()), ("names", names), ("options", options.clone())])?;
    let make = bind_callback(js, &state, move |[state, entry, _]| {
        let (name, grant) = (js.get(&entry, "0")?, js.get(&entry, "1")?);
        section(js, &state, name, grant)
    })?;
    let entries = if js.nullish(&grants) { js.array(&[])? } else { grants };
    let array = js.global_value("Array")?;
    let current = js.call(&array, "from", &[entries, make])?;
    let mut sections = js.elements(&current)?;
    tombstones(js, hooks, &options, &mut sections)?;
    if sections.is_empty() {
        return js.get(&options, "contextSections");
    }
    let captured = hook(
        js,
        hooks,
        "captureContextSections",
        &[js.get(&options, "contextSections")?],
    )?;
    let mut all = if js.nullish(&captured) {
        Vec::new()
    } else {
        js.elements(&js.call(&array, "from", &[captured])?)?
    };
    all.extend(sections);
    js.call(&js.global_value("Object")?, "freeze", &[js.array(&all)?])
}

fn section<J: Js>(js: J, state: &J::Value, name: J::Value, grant: J::Value) -> JsResult<J> {
    let hooks = js.get(state, "hooks")?;
    let catalog = js.get(&js.get(state, "options")?, "tools")?;
    let id = hook(js, &hooks, "programSectionId", std::slice::from_ref(&name))?;
    let data = js.record(&[
        ("hooks", hooks),
        ("name", name),
        ("grant", grant),
        ("programs", js.get(state, "names")?),
        ("catalog", catalog),
    ])?;
    let resolve = bind_callback(js, &data, move |[data, _, _]| resolve(js, &data))?;
    js.record(&[("id", id), ("resolve", resolve)])
}

fn resolve<J: Js>(js: J, data: &J::Value) -> JsResult<J> {
    let catalog = js.get(data, "catalog")?;
    let render = if js.nullish(&catalog) {
        js.undefined()
    } else {
        js.opt_get(
            &js.call(&catalog, "get", &[js.get(data, "name")?])?,
            "experimentalProgramContext",
        )?
    };
    if !js.truthy(&render) {
        return Ok(js.undefined());
    }
    let hooks = js.get(data, "hooks")?;
    let tools = hook(
        js,
        &hooks,
        "resolveGrant",
        &[js.get(data, "grant")?, catalog, js.get(data, "programs")?],
    )?;
    let failure = hook(js, &hooks, "grantSizeError", std::slice::from_ref(&tools))?;
    let text = if js.truthy(&failure) {
        let code = js.global_call("String", &[js.get(&failure, "code")?])?;
        js.call(&code, "concat", &[js.string(": "), js.get(&failure, "message")?])?
    } else {
        let listed = js.call(&js.global_value("Array")?, "from", &[js.call(&tools, "values", &[])?])?;
        let mut described = Vec::new();
        for tool in js.elements(&listed)? {
            if js.truthy(&tool) {
                described.push(hook(js, &hooks, "describe", &[tool])?);
            }
        }
        let frozen = js.call(&js.global_value("Object")?, "freeze", &[js.array(&described)?])?;
        js.invoke(&render, &js.undefined(), &[frozen])?
    };
    if js.is_undefined(&text) {
        return Ok(js.undefined());
    }
    js.record(&[("revision", text.clone()), ("text", text)])
}

/// Program sections already in history whose producers are no longer granted resolve to nothing.
fn tombstones<J: Js>(js: J, hooks: &J::Value, options: &J::Value, sections: &mut Vec<J::Value>) -> JsResult<J, ()> {
    let mut ids = Vec::with_capacity(sections.len());
    for section in sections.iter() {
        ids.push(js.get(section, "id")?);
    }
    let known = js.new_instance("Set", &[js.array(&ids)?])?;
    let array = js.global_value("Array")?;
    let producer_prefix = js.get(hooks, "CONTEXT_SECTION_PRODUCER_PREFIX")?;
    let prefix = js.call(&producer_prefix, "concat", &[js.string("program:")])?;
    let surface = js.call(
        &array,
        "from",
        &[js.call(&js.get(options, "history")?, "surface", &[])?],
    )?;
    for entry in js.elements(&surface)? {
        let source = js.get(&js.get(&entry, "message")?, "source")?;
        if !js.equal(&js.get(&source, "kind")?, &js.string("app"))
            || !js.truthy(&js.call(
                &js.get(&source, "producer")?,
                "startsWith",
                std::slice::from_ref(&prefix),
            )?)
        {
            continue;
        }
        let id = js.call(
            &js.get(&source, "producer")?,
            "slice",
            &[js.get(&producer_prefix, "length")?],
        )?;
        if js.truthy(&js.call(&known, "has", std::slice::from_ref(&id))?) {
            continue;
        }
        js.call(&known, "add", std::slice::from_ref(&id))?;
        let resolve = js.function(move |[_, _, _]| Ok(js.undefined()))?;
        sections.push(js.record(&[("id", id), ("resolve", resolve)])?);
    }
    Ok(())
}
