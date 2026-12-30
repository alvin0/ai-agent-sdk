use super::{Js, JsResult, Type, callback, identity, leaf_effect};
use crate::leaf::error_codes::REDACTED_IDENTITY_KEY;

pub(super) fn dispatch<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let action = js.text(&js.get_static(args, "0")?).unwrap_or_default();
    let store = js.get_static(args, "1")?;
    match action.as_str() {
        "describe" => describe(
            js,
            js.get_static(args, "3")?,
            js.get_static(args, "4")?,
            js.get_static(args, "5")?,
        ),
        "error" => {
            let report = describe(
                js,
                js.get_static(args, "4")?,
                js.get_static(args, "5")?,
                js.get_static(args, "6")?,
            )?;
            new_error(
                js,
                &store,
                (&js.get_static(args, "2")?, js.get_static(args, "3")?),
                report,
            )
        }
        "assert" => {
            let identities = js.get_static(args, "5")?;
            let conflict = identity::conflict(js, &identities)?;
            if js.nullish(&conflict) {
                return Ok(js.undefined());
            }
            let report = describe(
                js,
                js.get_static(args, "4")?,
                js.get_static(&conflict, "0")?,
                js.get_static(&conflict, "1")?,
            )?;
            let error = new_error(
                js,
                &store,
                (&js.get_static(args, "2")?, js.get_static(args, "3")?),
                report,
            )?;
            Err(js.throw(error))
        }
        "inherit" => inherit(js, &store, js.get_static(args, "3")?, js.get_static(args, "4")?),
        "is" => {
            let value = js.get_static(args, "3")?;
            if !matches!(js.type_of(&value), Type::Object | Type::Function) {
                return Ok(js.boolean(false));
            }
            js.call_static(&store, "has", &[value])
        }
        _ => Err(js.error("TypeError", "Unknown capability identity operation")),
    }
}

fn describe<J: Js>(js: J, namespace: J::Value, first: J::Value, second: J::Value) -> JsResult<J> {
    leaf_effect::freeze(
        js,
        js.record_static(&[
            ("namespace", namespace),
            ("key", js.string(REDACTED_IDENTITY_KEY)),
            ("firstIndex", first),
            ("secondIndex", second),
        ])?,
    )
}

fn new_error<J: Js>(js: J, store: &J::Value, (class, code): (&J::Value, J::Value), conflict: J::Value) -> JsResult<J> {
    let message = js.string(crate::agent_definition::capabilities::CONFLICT_MESSAGE);
    let error = js.construct(class, &[message, code])?;
    attach(js, store, error, conflict)
}

fn inherit<J: Js>(js: J, store: &J::Value, target: J::Value, source: J::Value) -> JsResult<J> {
    if !matches!(js.type_of(&source), Type::Object | Type::Function) {
        return Ok(target);
    }
    let conflict = js.call_static(store, "get", &[source])?;
    if js.is_undefined(&conflict) {
        return Ok(target);
    }
    attach(js, store, target, conflict)
}

fn attach<J: Js>(js: J, store: &J::Value, target: J::Value, value: J::Value) -> JsResult<J> {
    let property = js.record_static(&[
        ("value", value.clone()),
        ("enumerable", js.boolean(true)),
        ("configurable", js.boolean(false)),
        ("writable", js.boolean(false)),
    ])?;
    callback::call_sync(js, "defineProperty", || {
        js.call_static(
            &js.global_value("Object")?,
            "defineProperty",
            &[target.clone(), js.string("conflict"), property],
        )
    })?;
    js.call_static(store, "set", &[target.clone(), value])?;
    Ok(target)
}
