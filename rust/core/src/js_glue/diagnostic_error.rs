use super::{Js, JsResult, Type, callback};

pub(super) fn dispatch<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let action = js.text(&js.get_static(args, "0")?).unwrap_or_default();
    let value = js.get_static(args, "1")?;
    match action.as_str() {
        "own" => Ok(own_data(js, value, js.get_static(args, "2")?)),
        "message" => Ok(message(js, value)),
        "workerSetup" => {
            let outcome = js.object()?;
            if js.truthy(&js.get_static(args, "2")?) {
                js.set_static(&outcome, "kind", &js.string("cancelled"))?;
            } else {
                js.set_static(&outcome, "kind", &js.string("failed"))?;
                js.set_static(&outcome, "message", &message(js, value))?;
            }
            Ok(outcome)
        }
        "sessionFailure" => {
            let code = code(js, value, js.get_static(args, "2")?)?;
            let caller = js.truthy(&js.get_static(args, "3")?);
            let terminal = js.truthy(&js.get_static(args, "4")?);
            let result = failure([
                js.equal(&code, &js.string("LIFECYCLE_HOOK_STOP")),
                js.equal(&code, &js.string("LIFECYCLE_MODEL_SWITCH_DENIED")),
                caller,
                terminal,
            ]);
            let plan = js.object()?;
            if result != "propagate" {
                js.set_static(&plan, "end", &js.string("error"))?;
            }
            // SessionEnd may mutate the thrown object. Defer the live
            // brand, presence and getter probes until it has completed.
            if result == "endWithReport" {
                js.set_static(&plan, "brand", &js.global_value("Error")?)?;
                js.set_static(&plan, "field", &js.string("report"))?;
                js.set_static(&plan, "present", &js.string("report"))?;
            }
            js.set_static(&plan, "absent", &js.string("propagate"))?;
            Ok(plan)
        }
        "code" => code(js, value, js.get_static(args, "2")?),
        _ => Err(js.error("TypeError", "Unknown diagnostic error operation")),
    }
}

fn own_data<J: Js>(js: J, value: J::Value, key: J::Value) -> J::Value {
    let result = callback::call_sync(js, "ownErrorField", || {
        let owner = js.global_value("Object")?;
        let field = js.call_static(&owner, "getOwnPropertyDescriptor", &[value, key])?;
        if !js.is_undefined(&field) && js.has(&field, "value")? {
            js.get_static(&field, "value")
        } else {
            Ok(js.undefined())
        }
    });
    contain(js, result, js.undefined())
}

pub(super) fn message<J: Js>(js: J, error: J::Value) -> J::Value {
    let result = callback::call_sync(js, "messageOf", || {
        let source = if js.is_instance(&error, &js.global_value("Error")?)? {
            js.get_static(&error, "message")?
        } else {
            error
        };
        js.global_call("String", &[source])
    });
    contain(js, result, js.string("<unrenderable value>"))
}

pub(super) fn code<J: Js>(js: J, error: J::Value, fallback: J::Value) -> JsResult<J> {
    if !matches!(js.type_of(&error), Type::Object | Type::Function) {
        return Ok(js.undefined());
    }
    let direct = own_data(js, error.clone(), js.string("code"));
    if js.type_of(&direct) == Type::String && !js.equal(&direct, &js.string("AGENT_RUN_FAILED")) {
        Ok(direct)
    } else {
        callback::call_sync(js, "diagnosticCode", || js.invoke(&fallback, &js.undefined(), &[error]))
    }
}

fn contain<J: Js>(js: J, result: JsResult<J>, fallback: J::Value) -> J::Value {
    match result {
        Ok(value) => value,
        Err(error) => {
            let _ = js.caught(error);
            fallback
        }
    }
}

fn failure([stop, denied, caller, terminal]: [bool; 4]) -> &'static str {
    match (stop || denied, caller && !terminal) {
        (false, _) => "propagate",
        (true, true) => "endWithReport",
        (true, false) => "end",
    }
}
