mod reconcile;

use super::{
    Js, JsResult, Type,
    Type::Function,
    session::{bound, freeze},
    sync_policy::{default_fault, run_with, text},
};
use serde_json::Value;

pub(super) fn dispatch<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let operation = js.text(&js.get(args, "0")?).unwrap_or_default();
    let input = js.get(args, "1")?;
    let option = js.get(args, "2")?;
    match operation.as_str() {
        "section" => section(js, &input, &option),
        "sections" => sections(js, &input, &option),
        "reconciler" => reconcile::create(js, &input, option),
        "runtime" => {
            let reconcile = reconcile::create(js, &option, js.get(args, "3")?)?;
            js.set(&input, "reconcileSections", &reconcile).map(|()| js.undefined())
        }
        "reconcile" => {
            let call = [option, js.get(args, "3")?, js.get(args, "4")?];
            js.invoke(&js.get(&input, "reconcileSections")?, &js.undefined(), &call)
        }
        _ => Err(js.error("TypeError", "Unknown context section operation")),
    }
}

fn section<J: Js>(js: J, input: &J::Value, error_class: &J::Value) -> JsResult<J> {
    let mut captured = js.undefined();
    context_policy(js, error_class, ("contextDefine", &Value::Null), |kind, _| {
        match kind {
            "id" => return text(js, js.get(input, "id")?),
            "displayId" => return text(js, js.global_call("String", &[js.get(input, "id")?])?),
            "canResolve" => return Ok(Value::Bool(js.type_of(&js.get(input, "resolve")?) == Function)),
            "bind" => {
                let resolve = bound(js, input, "resolve", &[])?;
                let record = js.record(&[("id", js.get(input, "id")?), ("resolve", resolve)])?;
                if !js.is_undefined(&js.get(input, "retractionText")?) {
                    js.define(&record, "retractionText", &js.get(input, "retractionText")?)?;
                }
                captured = freeze(js, record)?;
            }
            _ => return Err(js.error("Error", "Unknown context section effect")),
        }
        Ok(Value::Null)
    })?;
    Ok(captured)
}

fn sections<J: Js>(js: J, input: &J::Value, error_class: &J::Value) -> JsResult<J> {
    let absent = js.is_undefined(input);
    if !js.nullish(input) && !js.is_array(input)? {
        let source = js.global_call("Object", std::slice::from_ref(input))?;
        let iterator = js.get_static(&js.global_value("Symbol")?, "iterator")?;
        if !js.truthy(&js.call_static(&js.global_value("Reflect")?, "has", &[source, iterator])?) {
            return Err(js.error("TypeError", "contextSections.map is not a function"));
        }
        let list = js.array(&[])?;
        super::iterable::walk(js, input, Some("contextSections"), |value| {
            js.call_static(&list, "push", &[value])?;
            Ok(true)
        })?;
        return sections(js, &list, error_class);
    }
    let mut index = 0;
    let captured = js.array(&[])?;
    let mode = if absent { Value::Null } else { Value::Bool(true) };
    context_policy(js, error_class, ("contextCapture", &mode), |_, _| {
        while !absent && f64::from(index) < js.numeric(&js.get(input, "length")?).unwrap_or_default() {
            let key = index.to_string();
            index += 1;
            if js.has(input, &key)? {
                let section = section(js, &js.get(input, &key)?, error_class)?;
                js.set(&captured, &key, &section)?;
                return text(js, js.get(&section, "id")?);
            }
        }
        Ok(Value::Null)
    })?;
    if absent {
        return Ok(js.undefined());
    }
    js.set(&captured, "length", &js.get(input, "length")?)?;
    freeze(js, captured)
}

fn context_policy<J: Js>(
    js: J,
    error_class: &J::Value,
    (operation, input): (&str, &Value),
    effect: impl FnMut(&str, Value) -> JsResult<J, Value>,
) -> JsResult<J, Value> {
    run_with::<J>((crate::agent_definition::policy, operation, input), effect, |fault| {
        if fault.name == "CONTEXT_SECTION_INVALID" && js.type_of(error_class) == Type::Function {
            return match js.construct(error_class, &[js.string(&fault.message), js.string(fault.name)]) {
                Ok(error) => js.throw(error),
                Err(error) => error,
            };
        }
        default_fault(js, fault)
    })
}
