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
        js.call_static(&grants, "keys", &[])?
    };
    let names = js.new_instance("Set", &[keys])?;
    let state = js.record_static(&[("hooks", hooks.clone()), ("names", names), ("options", options.clone())])?;
    let make = bind_callback(js, &state, move |[state, entry, _]| {
        let (name, grant) = (js.get_static(&entry, "0")?, js.get_static(&entry, "1")?);
        section(js, &state, name, grant)
    })?;
    let entries = if js.nullish(&grants) { js.array(&[])? } else { grants };
    let array = js.global_value("Array")?;
    let current = js.call_static(&array, "from", &[entries, make])?;
    let mut sections = js.elements(&current)?;
    tombstones(js, hooks, &options, &mut sections)?;
    if sections.is_empty() {
        return js.get_static(&options, "contextSections");
    }
    let captured = hook(
        js,
        hooks,
        "captureContextSections",
        &[js.get_static(&options, "contextSections")?],
    )?;
    let mut all = if js.nullish(&captured) {
        Vec::new()
    } else {
        js.elements(&js.call_static(&array, "from", &[captured])?)?
    };
    all.extend(sections);
    js.call_static(&js.global_value("Object")?, "freeze", &[js.array(&all)?])
}

fn section<J: Js>(js: J, state: &J::Value, name: J::Value, grant: J::Value) -> JsResult<J> {
    let hooks = js.get_static(state, "hooks")?;
    let catalog = js.get_static(&js.get_static(state, "options")?, "tools")?;
    let id = hook(js, &hooks, "programSectionId", std::slice::from_ref(&name))?;
    let data = js.record_static(&[
        ("hooks", hooks),
        ("name", name),
        ("grant", grant),
        ("programs", js.get_static(state, "names")?),
        ("catalog", catalog),
    ])?;
    let resolve = bind_callback(js, &data, move |[data, _, _]| resolve(js, &data))?;
    js.record_static(&[("id", id), ("resolve", resolve)])
}

fn resolve<J: Js>(js: J, data: &J::Value) -> JsResult<J> {
    let catalog = js.get_static(data, "catalog")?;
    let render = if js.nullish(&catalog) {
        js.undefined()
    } else {
        js.opt_get_static(
            &js.call_static(&catalog, "get", &[js.get_static(data, "name")?])?,
            "experimentalProgramContext",
        )?
    };
    if !js.truthy(&render) {
        return Ok(js.undefined());
    }
    let hooks = js.get_static(data, "hooks")?;
    let tools = hook(
        js,
        &hooks,
        "resolveGrant",
        &[js.get_static(data, "grant")?, catalog, js.get_static(data, "programs")?],
    )?;
    let failure = hook(js, &hooks, "grantSizeError", std::slice::from_ref(&tools))?;
    let text = if js.truthy(&failure) {
        let code = js.global_call("String", &[js.get_static(&failure, "code")?])?;
        js.call_static(&code, "concat", &[js.string(": "), js.get_static(&failure, "message")?])?
    } else {
        let listed = js.call_static(
            &js.global_value("Array")?,
            "from",
            &[js.call_static(&tools, "values", &[])?],
        )?;
        let mut described = Vec::new();
        for tool in js.elements(&listed)? {
            if js.truthy(&tool) {
                described.push(hook(js, &hooks, "describe", &[tool])?);
            }
        }
        let frozen = js.call_static(&js.global_value("Object")?, "freeze", &[js.array(&described)?])?;
        js.invoke(&render, &js.undefined(), &[frozen])?
    };
    if js.is_undefined(&text) {
        return Ok(js.undefined());
    }
    js.record_static(&[("revision", text.clone()), ("text", text)])
}

/// Program sections already in history whose producers are no longer granted resolve to nothing.
fn tombstones<J: Js>(js: J, hooks: &J::Value, options: &J::Value, sections: &mut Vec<J::Value>) -> JsResult<J, ()> {
    let mut ids = Vec::with_capacity(sections.len());
    for section in sections.iter() {
        ids.push(js.get_static(section, "id")?);
    }
    let known = js.new_instance("Set", &[js.array(&ids)?])?;
    let array = js.global_value("Array")?;
    let producer_prefix = js.get_static(hooks, "CONTEXT_SECTION_PRODUCER_PREFIX")?;
    let prefix = js.call_static(&producer_prefix, "concat", &[js.string("program:")])?;
    let surface = js.call_static(
        &array,
        "from",
        &[js.call_static(&js.get_static(options, "history")?, "surface", &[])?],
    )?;
    for entry in js.elements(&surface)? {
        let source = js.get_static(&js.get_static(&entry, "message")?, "source")?;
        if !js.equal(&js.get_static(&source, "kind")?, &js.string("app"))
            || !js.truthy(&js.call_static(
                &js.get_static(&source, "producer")?,
                "startsWith",
                std::slice::from_ref(&prefix),
            )?)
        {
            continue;
        }
        let id = js.call_static(
            &js.get_static(&source, "producer")?,
            "slice",
            &[js.get_static(&producer_prefix, "length")?],
        )?;
        if js.truthy(&js.call_static(&known, "has", std::slice::from_ref(&id))?) {
            continue;
        }
        js.call_static(&known, "add", std::slice::from_ref(&id))?;
        let resolve = js.function(move |[_, _, _]| Ok(js.undefined()))?;
        sections.push(js.record_static(&[("id", id), ("resolve", resolve)])?);
    }
    Ok(())
}
