use super::{Js, JsResult};
use crate::{
    js_glue::{Type, composition::to_host},
    team::Roster,
};
use std::cell::RefCell;

pub(super) fn dispatch<J: Js>(js: J, args: J::Value, hooks: J::Value) -> JsResult<J> {
    let name = js.text(&js.get(&args, "0")?).unwrap_or_default();
    let owner = js.get(&args, "1")?;
    match name.as_str() {
        "register" => {
            let values = map(js, &hooks, "internals")?;
            js.call(&values, "set", &[owner, js.get(&args, "2")?])?;
            Ok(js.undefined())
        }
        "get" => {
            let values = map(js, &hooks, "internals")?;
            let value = js.call(&values, "get", std::slice::from_ref(&owner))?;
            match js.type_of(&value) {
                Type::Undefined => Err(js.error("TypeError", "managed agent team requires an SDK AgentTeam instance")),
                Type::Function => {
                    let bound = js.invoke(&value, &js.undefined(), std::slice::from_ref(&owner))?;
                    js.call(&values, "set", &[owner, bound.clone()])?;
                    Ok(bound)
                }
                _ => Ok(value),
            }
        }
        "apply" => apply(js, &hooks, owner, js.get(&args, "2")?),
        _ => Err(js.error("TypeError", "Unknown team internals command")),
    }
}

fn map<J: Js>(js: J, hooks: &J::Value, name: &str) -> JsResult<J> {
    let map = js.get(hooks, name)?;
    if !js.is_undefined(&map) {
        return Ok(map);
    }
    let map = js.new_instance("WeakMap", &[])?;
    js.set(hooks, name, &map)?;
    Ok(map)
}

fn apply<J: Js>(js: J, hooks: &J::Value, owner: J::Value, command: J::Value) -> JsResult<J> {
    let states = map(js, hooks, "managedStates")?;
    let mut state = js.call(&states, "get", std::slice::from_ref(&owner))?;
    if js.is_undefined(&state) {
        let owned = RefCell::new(Roster::new(String::new(), 0.0));
        state = js.function(move |[command, _, _]| {
            let json = js.text(&js.stringify(command)?).unwrap_or_default();
            let input = serde_json::from_str(&json).map_err(|error| js.error("Error", &error.to_string()))?;
            let result = owned.borrow_mut().command(&input);
            let result = result.map_err(|error| js.error("Error", &error))?;
            to_host(js, &result)
        })?;
        js.call_static(&states, "set", &[owner, state.clone()])?;
    }
    js.invoke(&state, &js.undefined(), &[command])
}
