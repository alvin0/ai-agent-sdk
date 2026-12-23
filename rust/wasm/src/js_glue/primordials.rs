// Capture both owners and members before any SDK entry is invoked.
use ai_agent_sdk_core::js_glue::KeyMap;
use js_sys::{Array, Function, Reflect};
use wasm_bindgen::{JsCast, JsValue, prelude::wasm_bindgen};

type ResultValue = Result<JsValue, JsValue>;

// A private null-prototype receiver keeps calls independent of subsequent
// changes to Function.prototype.call, including the error path for non-functions.
#[wasm_bindgen]
extern "C" {
    type Calls;
    #[wasm_bindgen(catch, method, structural, js_name=invoke)]
    fn invoke0(this: &Calls, f: &JsValue, r: &JsValue) -> Result<JsValue, JsValue>;
    #[wasm_bindgen(catch, method, structural, js_name=invoke)]
    fn invoke1(this: &Calls, f: &JsValue, r: &JsValue, a: &JsValue) -> Result<JsValue, JsValue>;
    #[wasm_bindgen(catch, method, structural, js_name=invoke)]
    fn invoke2(this: &Calls, f: &JsValue, r: &JsValue, a: &JsValue, b: &JsValue) -> Result<JsValue, JsValue>;
    #[wasm_bindgen(catch, method, structural, js_name=invoke)]
    fn invoke3(
        this: &Calls,
        f: &JsValue,
        r: &JsValue,
        a: &JsValue,
        b: &JsValue,
        c: &JsValue,
    ) -> Result<JsValue, JsValue>;
    #[wasm_bindgen(catch, method, structural, js_name=invoke)]
    fn invoke4(
        this: &Calls,
        f: &JsValue,
        r: &JsValue,
        a: &JsValue,
        b: &JsValue,
        c: &JsValue,
        d: &JsValue,
    ) -> Result<JsValue, JsValue>;
    #[wasm_bindgen(catch, method, structural, js_name=apply)]
    fn apply_array(this: &Calls, f: &JsValue, r: &JsValue, args: &JsValue) -> Result<JsValue, JsValue>;
}

type Owners = KeyMap<&'static str, JsValue>;
type Members = KeyMap<&'static str, Vec<(&'static str, JsValue)>>;

struct Table {
    calls: Calls,
    owners: Owners,
    members: Members,
    bind: JsValue,
}

thread_local! {
    static TABLE: Result<Table,JsValue> = capture_table();
}

const FAMILIES: &[(&str, &[&str])] = &[
    (
        "Object",
        &[
            "getOwnPropertyDescriptor",
            "getOwnPropertyDescriptors",
            "getPrototypeOf",
            "prototype",
            "create",
            "defineProperties",
            "defineProperty",
            "assign",
            "keys",
            "entries",
            "fromEntries",
            "hasOwn",
            "freeze",
        ],
    ),
    (
        "Reflect",
        &["get", "apply", "set", "has", "ownKeys", "construct", "defineProperty"],
    ),
    ("JSON", &["parse", "stringify"]),
    ("TypeError", &[]),
    ("Symbol", &["hasInstance", "iterator", "asyncIterator", "for"]),
    ("Function", &["prototype"]),
    ("Promise", &["prototype", "resolve", "reject", "race", "withResolvers"]),
    ("Array", &["isArray", "from"]),
    ("WeakRef", &[]),
    ("queueMicrotask", &[]),
];

#[wasm_bindgen(start, private)]
fn init_primordials() -> Result<(), JsValue> {
    TABLE.with(|t| t.as_ref().map(|_| ()).map_err(Clone::clone))
}

fn missing() -> JsValue {
    JsValue::from_str("Missing JS intrinsic")
}

fn bind_to(bind: &JsValue, function: &JsValue, receiver: &JsValue) -> ResultValue {
    Reflect::apply(bind.unchecked_ref::<Function>(), function, &Array::of1(receiver))
}

fn capture_members() -> Result<(Owners, Members), JsValue> {
    let global = js_sys::global();
    let mut owners = Owners::default();
    let mut members = Members::default();
    for &(family, keys) in FAMILIES.iter().chain(&[
        ("Function.prototype", &["bind", "call"][..]),
        ("Promise.prototype", &["then"][..]),
    ]) {
        let owner = if let Some((name, _)) = family.split_once('.') {
            Reflect::get(owners.get(name).ok_or_else(missing)?, &"prototype".into())?
        } else {
            Reflect::get(&global, &family.into())?
        };
        if owner.is_undefined() {
            continue;
        }
        for &key in keys {
            let value = Reflect::get(&owner, &key.into())?;
            members.entry(key).or_insert_with(Vec::new).push((family, value));
        }
        owners.insert(family, owner);
    }
    Ok((owners, members))
}

fn capture_table() -> Result<Table, JsValue> {
    let (owners, members) = capture_members()?;
    let calls = super::descriptor_object(&JsValue::NULL)?;
    let call = &members.get("call").and_then(|v| v.first()).ok_or_else(missing)?.1;
    let bind = members
        .get("bind")
        .and_then(|v| v.first())
        .ok_or_else(missing)?
        .1
        .clone();
    let invoke = bind_to(&bind, call, call)?;
    Reflect::set(&calls, &"invoke".into(), &invoke)?;
    Reflect::set(
        &calls,
        &"apply".into(),
        &members.get("apply").and_then(|v| v.first()).ok_or_else(missing)?.1,
    )?;
    let table = Table {
        bind,
        calls: calls.unchecked_into(),
        owners,
        members,
    };
    Ok(table)
}

fn with<T>(f: impl FnOnce(&Table) -> T) -> T {
    TABLE.with(|slot| f(slot.as_ref().unwrap_or_else(|err| wasm_bindgen::throw_val(err.clone()))))
}

pub(super) fn global(key: &str) -> Option<super::Value> {
    if key == "TypeError" || key.contains('.') {
        return None;
    }
    with(|t| {
        t.owners
            .get_key_value(key)
            .map(|(family, v)| super::Value(v.clone(), Some(family)))
    })
}

pub(super) fn member(family: &str, key: &str) -> Option<JsValue> {
    if family == "JSON" || (family == "Object" && key == "freeze") {
        return None;
    }
    with(|t| {
        t.members
            .get(key)?
            .iter()
            .find(|(owner, _)| *owner == family)
            .map(|(_, v)| v.clone())
    })
}

pub(super) fn bad_constructor(nullish: bool) -> ResultValue {
    let message = if nullish {
        "Cannot convert undefined or null to object"
    } else {
        "Constructor must be a function"
    };
    with(|t| {
        t.calls.invoke1(
            t.owners.get("TypeError").ok_or_else(missing)?,
            &JsValue::UNDEFINED,
            &message.into(),
        )
    })
}

pub(super) fn bind(function: &JsValue, args: &[super::Value]) -> ResultValue {
    with(|t| invoke(&t.bind, function, args))
}

pub(super) fn invoke(function: &JsValue, receiver: &JsValue, args: &[super::Value]) -> ResultValue {
    with(|t| {
        let calls = &t.calls;
        let apply = || calls.apply_array(function, receiver, &array(args)?);
        let result = match args {
            [] => calls.invoke0(function, receiver),
            [a] => calls.invoke1(function, receiver, a),
            [a, b] => calls.invoke2(function, receiver, a, b),
            [a, b, c] => calls.invoke3(function, receiver, a, b, c),
            [a, b, c, d] => calls.invoke4(function, receiver, a, b, c, d),
            _ => return apply(),
        };
        if result.is_err() && !function.is_function() {
            return apply();
        }
        result
    })
}

pub(super) fn builtin(family: &str, key: &str, args: &[&JsValue]) -> ResultValue {
    with(|t| {
        let receiver = t.owners.get(family).ok_or_else(missing)?;
        let method = &t
            .members
            .get(key)
            .ok_or_else(missing)?
            .iter()
            .find(|(name, _)| *name == family)
            .ok_or_else(missing)?
            .1;
        match args {
            [a] => t.calls.invoke1(method, receiver, a),
            [a, b] => t.calls.invoke2(method, receiver, a, b),
            [a, b, c] => t.calls.invoke3(method, receiver, a, b, c),
            _ => unreachable!(),
        }
    })
}

// Never spread a data-sized slice or let wasm-bindgen marshal it through
// Array.prototype.push. An inherited index setter would see the values.
pub(super) use super::record::list as array;

pub(super) fn construct(function: &JsValue, args: &[super::Value]) -> ResultValue {
    builtin("Reflect", "construct", &[function, &array(args)?])
}

pub(super) fn observe(value: &JsValue, fulfilled: &JsValue, rejected: &JsValue) -> Result<(), JsValue> {
    let promise = builtin("Promise", "resolve", &[value])?;
    with(|t| {
        t.calls.invoke2(
            &t.members.get("then").and_then(|v| v.first()).ok_or_else(missing)?.1,
            &promise,
            fulfilled,
            rejected,
        )
    })
    .map(drop)
}

pub(super) fn object() -> ResultValue {
    with(|t| {
        t.calls
            .invoke0(t.owners.get("Object").ok_or_else(missing)?, &JsValue::UNDEFINED)
    })
}
