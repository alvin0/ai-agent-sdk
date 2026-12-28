//! Bind store receivers to the engine methods which can access them.
use super::{Js, JsResult, Type};
use crate::run_engine::store_call;

const SESSION: &[&str] = &[
    "start",
    "startStream",
    "startAttached",
    "startTurn",
    "resumeTurn",
    "inject",
    "selectCompaction",
    "commitCompaction",
    "canCompact",
    "hasUnansweredInput",
];
const TEAM: &[&str] = &[
    "apply",
    "configureManaged",
    "finishWorkerSetups",
    "admitWorker",
    "sendLocalMessage",
    "spawnLocal",
    "startControl",
    "resumeControl",
    "inject",
    "stageStart",
    "finishMail",
    "advanceLeadJoin",
    "finishLinkedSend",
    "finishPeerWake",
    "cancelMember",
    "closeWorker",
];

pub(super) fn session<J: Js>(js: J, engine: &J::Value, handle: &J::Value, memory: J::Value) -> JsResult<J, ()> {
    let owner = js.opt_get_static(handle, "callerHistory")?;
    if !js.is_undefined(&owner) || !js.is_undefined(&memory) {
        let stores = js.array(&[owner, memory])?;
        js.set_static(engine, "callerStores", &stores)?;
        bind(js, engine, SESSION, &stores)?;
    }
    Ok(())
}

pub(super) fn team<J: Js>(js: J, engine: &J::Value, owner: J::Value) -> JsResult<J> {
    let mut stores = js.get_static(engine, "callerStores")?;
    if js.is_undefined(&stores) {
        stores = js.array(&[])?;
        js.set_static(engine, "callerStores", &stores)?;
        bind(js, engine, TEAM, &stores)?;
    }
    let id = js.get_static(&stores, "length")?;
    js.call_static(&stores, "push", &[owner])?;
    Ok(id)
}

pub(super) fn extend<J: Js>(js: J, engine: &J::Value, history: J::Value, memory: J::Value) -> JsResult<J, ()> {
    let stores = js.get_static(engine, "callerStores")?;
    if js.is_undefined(&stores) {
        let handle = js.record_static(&[("callerHistory", history)])?;
        return session(js, engine, &handle, memory);
    }
    for (key, value) in [("0", history), ("1", memory)] {
        if !js.is_undefined(&value) {
            js.set_static(&stores, key, &value)?;
        }
    }
    Ok(())
}

fn bind<J: Js>(js: J, engine: &J::Value, methods: &[&'static str], stores: &J::Value) -> JsResult<J, ()> {
    let object = js.global_value("Object")?;
    for &name in methods {
        let original = js.get_static(engine, name)?;
        if js.type_of(&original) != Type::Function {
            continue;
        }
        let state = js.record_static(&[
            ("engine", engine.clone()),
            ("method", original),
            ("stores", stores.clone()),
        ])?;
        let callback = js.variadic(&state, invoke)?;
        let property = js.record_static(&[("value", callback)])?;
        js.call_static(&object, "defineProperty", &[engine.clone(), js.string(name), property])?;
    }
    Ok(())
}

pub(super) fn errors<J: Js>(js: J, engine: &J::Value, effects: &J::Value) -> JsResult<J, ()> {
    let stores = js.get_static(engine, "callerStores")?;
    if !js.is_undefined(&stores) {
        js.set_static(&stores, "errors", &js.get_static(effects, "errors")?)?;
    }
    Ok(())
}

fn invoke<J: Js>(js: J, state: J::Value, args: &[J::Value]) -> JsResult<J> {
    let [engine, method, stores] = js.read_slots(&state, ["engine", "method", "stores"])?;
    let result = js.object()?;
    let failure = result.clone();
    let port = move |index: u32, key, input: &str| {
        let read = || {
            if key == "storeError" {
                let errors = js.get_static(&stores, "errors")?;
                let n = js.get_static(&errors, "length")?;
                js.call_static(&errors, "push", &[js.get_static(&failure, "cause")?])?;
                js.set_static(&failure, "handled", &js.boolean(true))?;
                return Ok(js.text(&js.stringify(n)?));
            }
            let receiver = js.get(&stores, &index.to_string())?;
            let mut params = js.elements(&js.parse(js.string(input))?)?;
            let method = if key == "recordAssistant" {
                params.push(js.undefined());
                "append"
            } else {
                key
            };
            let value = js.call_static(&receiver, method, &params)?;
            if js.is_undefined(&value) {
                return Ok(Some("null".to_owned()));
            }
            Ok(js.text(&js.stringify(value)?))
        };
        match read() {
            Ok(value) => value,
            Err(error) => {
                let cause = js.caught(error).ok()?;
                js.set_static(&failure, "cause", &cause).ok()?;
                None
            }
        }
    };
    let response = store_call::during(Box::new(port), || js.invoke(&method, &engine, args));
    let response = match response {
        Err(error) => Err(js.caught(error)?),
        Ok(value) => Ok(value),
    };
    if js.owns_slot(&result, "cause")? && !js.owns_slot(&result, "handled")? {
        return Err(js.throw(js.get_static(&result, "cause")?));
    }
    response.map_err(|error| js.throw(error))
}
