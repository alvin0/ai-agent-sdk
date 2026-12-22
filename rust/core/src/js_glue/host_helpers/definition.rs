use super::{Js, JsResult, Type, json};

fn descriptor<J: Js>(js: J, source: &J::Value, key: &str) -> JsResult<J> {
    // tool-admission.ts scalar and tool-definition-checks.ts own
    js.call_labeled(
        &js.get_object_static(&js.global()?, "Object")?,
        ("getOwnPropertyDescriptor", "Object.getOwnPropertyDescriptor"),
        &[source.clone(), js.string(key)],
    )
}

fn invalid<J: Js>(js: J, hooks: &J::Value) -> J::Error {
    js.call_static(hooks, "invalid", &[])
        .map_or_else(|e| e, |v| js.throw(v))
}

pub(super) fn admit<J: Js>(js: J, source: J::Value, reflection: J::Value, hooks: J::Value) -> JsResult<J> {
    let captured = js.get_object_static(&hooks, "captured")?;
    let arg = std::slice::from_ref(&source);
    if js.truthy(&js.call_static(&captured, "has", arg)?)
        && js.truthy(&js.call_static(&hooks, "isGeneratedControl", arg)?)
    {
        return Ok(source);
    }
    if !matches!(js.type_of(&source), Type::Object | Type::Function) {
        return Err(invalid(js, &hooks));
    }
    let own = |key| {
        let desc = descriptor(js, &source, key)?;
        if js.is_undefined(&desc) && key == "experimentalOutputSchema" {
            return Ok(js.undefined());
        }
        if js.is_undefined(&desc) || !js.has(&desc, "value")? {
            return Err(invalid(js, &hooks));
        }
        js.get_object_static(&desc, "value")
    };
    let name = own("name")?;
    let description = own("description")?;
    if js.type_of(&name) != Type::String || js.type_of(&description) != Type::String {
        return Err(invalid(js, &hooks));
    }
    let parameters = own("parameters")?;
    let output = own("experimentalOutputSchema")?;
    let definition = js.record_static(&[
        ("name", name),
        ("description", description),
        ("outputSchema", output),
        ("captured", captured),
    ])?;
    behavior(js, &source, &hooks, &definition)?;
    js.write_slot(
        &definition,
        "control",
        &js.call_static(&hooks, "isGeneratedControl", arg)?,
    )?;
    for key in ["invalid", "markControl", "markCapturedOutputSchema"] {
        js.write_slot(&definition, key, &js.get_object_static(&hooks, key)?)?;
    }
    json::schema(js, [parameters, js.undefined(), definition], reflection)
}

fn behavior<J: Js>(js: J, source: &J::Value, hooks: &J::Value, definition: &J::Value) -> JsResult<J, ()> {
    let mut facts = 0.0;
    for key in [
        "execute",
        "parse",
        "render",
        "meta",
        "isConcurrencySafe",
        "experimentalProgramContext",
    ] {
        // tool-admission.ts:15 permits inherited methods.
        let method = js.call_labeled(
            &js.get_object_static(&js.global()?, "Reflect")?,
            ("get", "Reflect.get"),
            &[source.clone(), js.string(key)],
        )?;
        let (tag, value) = match js.type_of(&method) {
            Type::Undefined => (1, js.undefined()),
            Type::Function => (2, js.call_static(hooks, "bindToolMethod", &[method, source.clone()])?),
            _ => (5, js.undefined()),
        };
        js.write_slot(definition, key, &value)?;
        facts = facts * 16.0 + f64::from(tag);
    }
    for key in [
        "timeoutMs",
        "maxOutputTokens",
        "budgetExempt",
        "awaitsPerson",
        "completionExempt",
        "omitResultValue",
    ] {
        let desc = descriptor(js, source, key)?;
        let value = js.opt_get_static(&desc, "value")?;
        let tag = if js.is_undefined(&desc) {
            0
        } else if !js.has(&desc, "value")? {
            6
        } else if js.is_undefined(&value) {
            1
        } else if js.equal(&value, &js.boolean(true)) {
            3
        } else if js.type_of(&value) == Type::Number {
            4
        } else {
            5
        };
        js.write_slot(definition, key, &value)?;
        facts = facts * 16.0 + f64::from(tag);
    }
    js.write_slot(definition, "facts", &js.number(facts))
}

pub(super) fn publish<J: Js>(
    js: J,
    definition: &J::Value,
    [parameters, timeout, output]: [J::Value; 3],
) -> JsResult<J> {
    let [name, description, captured] = js.read_slots(definition, ["name", "description", "captured"])?;
    let tool = js.record_static(&[("name", name), ("description", description), ("parameters", parameters)])?;
    js.write_slot(definition, "timeoutMs", &timeout)?;
    js.write_slot(definition, "experimentalOutputSchema", &output)?;
    for key in [
        "parse",
        "execute",
        "render",
        "meta",
        "timeoutMs",
        "isConcurrencySafe",
        "experimentalProgramContext",
        "omitResultValue",
        "budgetExempt",
        "awaitsPerson",
        "completionExempt",
        "maxOutputTokens",
        "experimentalOutputSchema",
    ] {
        let value = js.get_object_static(definition, key)?;
        if !js.is_undefined(&value) {
            js.write_slot(&tool, key, &value)?;
        }
    }
    // tool-admission.ts:61
    let tool = js.call_labeled(
        &js.get_object_static(&js.global()?, "Object")?,
        ("freeze", "Object.freeze"),
        &[tool],
    )?;
    js.call_static(&captured, "add", std::slice::from_ref(&tool))?;
    Ok(tool)
}
