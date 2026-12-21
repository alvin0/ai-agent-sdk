use super::{Js, JsResult, overlay};
use crate::js_glue::{Type, callback::bind_callback, promise::promise};

pub(super) fn dispatch<J: Js>(js: J, args: J::Value, hooks: J::Value) -> JsResult<J> {
    let op = js.text(&js.get(&args, "0")?).unwrap_or_default();
    let first = js.get(&args, "1")?;
    let second = js.get(&args, "2")?;
    match op.as_str() {
        "merge" => merge(js, first, second),
        "history" => history(js, &hooks, first, second),
        "definition" => promise(js, |scope| async move {
            scope.wait_result(definition(js, &hooks, &first, second)).await
        }),
        "roleCode" => role_code(js, &hooks, [first, second, js.get(&args, "3")?, js.get(&args, "4")?]),
        _ => Err(js.error("TypeError", "Unknown worker session command")),
    }
}

fn merge<J: Js>(js: J, base: J::Value, scoped: J::Value) -> JsResult<J> {
    let scoped = if js.nullish(&scoped) { js.object()? } else { scoped };
    let object = js.global_value("Object")?;
    let entries = js.call(&object, "entries", &[scoped])?;
    let defined = js.function(move |[pair, _, _]| {
        let value = js.get(&pair, "1")?;
        Ok(js.boolean(!js.is_undefined(&value)))
    })?;
    let entries = js.call(&entries, "filter", &[defined])?;
    let result = overlay(js, base, &[])?;
    js.spread(&result, js.call(&object, "fromEntries", &[entries])?)?;
    Ok(result)
}

fn history<J: Js>(js: J, hooks: &J::Value, lead: J::Value, limits: J::Value) -> JsResult<J> {
    let snapshot = js.call(&lead, "snapshot", &[])?;
    let entries = js.call(hooks, "completedHistoryPrefix", &[js.get(&snapshot, "history")?])?;
    let snapshot = js.record(&[("version", js.number(1.0)), ("entries", entries)])?;
    let limits = if js.nullish(&limits) { js.object()? } else { limits };
    js.call(&js.get(hooks, "History")?, "fromSnapshot", &[snapshot, limits])
}

fn definition<J: Js>(js: J, hooks: &J::Value, options: &J::Value, request: J::Value) -> JsResult<J> {
    if !js.is_undefined(&js.get(options, "workerFactory")?) {
        return js.call(options, "workerFactory", &[request]);
    }
    let template = js.get(options, "workerTemplate")?;
    let template = if js.nullish(&template) {
        inherited(js, hooks, options)?
    } else {
        template
    };
    let specialty = if js.is_undefined(&js.get(&request, "specialty")?) {
        js.string("")
    } else {
        js.call(
            &js.string(" Your specialization is: "),
            "concat",
            &[js.get(&request, "specialty")?, js.string(".")],
        )?
    };
    let name = js.get(&request, "name")?;
    let instruction = js.get(&template, "instructions")?;
    let instruction = js.call(&js.global_call("String", &[instruction])?, "concat", &[specialty])?;
    let replacement = js.record(&[
        ("id", name),
        ("name", js.get(&request, "name")?),
        ("instructions", instruction),
    ])?;
    js.call(hooks, "cloneAgent", &[template, replacement])
}

fn inherited<J: Js>(js: J, hooks: &J::Value, options: &J::Value) -> JsResult<J> {
    let lead = js.get(options, "lead")?;
    js.get(&lead, "experimentalCodeMode")?;
    let result = js.object()?;
    js.copy_except(&result, &lead, &["experimentalCodeMode"])?;
    let code = js.call(hooks, "inheritedCodeMode", std::slice::from_ref(options))?;
    if !js.is_undefined(&code) {
        js.set(&result, "experimentalCodeMode", &code)?;
    }
    if js.equal(&js.get(options, "inheritLeadTools")?, &js.boolean(false)) {
        js.set(&result, "nativeTools", &js.array(&[])?)?;
        js.set(&result, "skills", &js.array(&[])?)?;
        js.set(&result, "skillIds", &js.undefined())?;
    }
    Ok(result)
}

fn role_code<J: Js>(js: J, hooks: &J::Value, [definition, tools, available, session]: [J::Value; 4]) -> JsResult<J> {
    let config = js.get(&definition, "experimentalCodeMode")?;
    if !js.truthy(&config) || js.equal(&session, &js.boolean(false)) {
        return Ok(js.boolean(false));
    }
    let config = if js.equal(&config, &js.boolean(true)) {
        js.object()?
    } else {
        config
    };
    let name = js.get(&config, "toolName")?;
    let name = if js.nullish(&name) { js.string("run_code") } else { name };
    if !js.truthy(&js.call(&tools, "includes", std::slice::from_ref(&name))?) {
        return Ok(js.boolean(false));
    }
    let allow = js.opt_get(&session, "allow")?;
    let allow = if js.nullish(&allow) {
        js.get(&config, "allow")?
    } else {
        allow
    };
    let allow = if js.truthy(&allow) {
        js.call(hooks, "captureAllow", &[allow])?
    } else {
        available
    };
    let data = js.record(&[("name", name), ("tools", tools)])?;
    let choose = bind_callback(js, &data, move |[data, child, _]| {
        if js.equal(&child, &js.get(&data, "name")?) {
            return Ok(js.boolean(false));
        }
        if js.type_of(&child) != Type::String {
            return Ok(js.boolean(true));
        }
        js.call(&js.get(&data, "tools")?, "includes", &[child])
    })?;
    let allow = js.call(&allow, "filter", &[choose])?;
    overlay(js, session, &[("allow", js.call(hooks, "inheritedAllow", &[allow])?)])
}
