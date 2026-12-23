use super::{Hooks, Js, JsResult};
use crate::js_glue::Type;

pub(super) fn matches<J: Js>(hooks: &Hooks<J>, event: J::Value, input: J::Value, matcher: J::Value) -> JsResult<J> {
    let js = hooks.js;
    let tag = match js.type_of(&matcher) {
        Type::Undefined => js.null(),
        Type::String => matcher.clone(),
        _ => js.boolean(false),
    };
    let facts = js.record_static(&[("event", event), ("matcher", tag)])?;
    hooks.policy("hookMatch", facts, move |effect, value| {
        if js.equal(&effect, &js.string("regex")) {
            return js.call_static(
                &js.new_instance("RegExp", std::slice::from_ref(&matcher))?,
                "test",
                &[value],
            );
        }
        let mut subject = input.clone();
        for key in js.elements(&value)? {
            subject = if js.type_of(&subject) == Type::Object {
                super::super::at(js, &subject, &key)?
            } else {
                js.undefined()
            };
        }
        Ok(if js.type_of(&subject) == Type::String {
            subject
        } else {
            js.null()
        })
    })
}

pub(super) fn validate<J: Js>(hooks: &Hooks<J>, event: J::Value, value: J::Value, background: bool) -> JsResult<J> {
    let js = hooks.js;
    let output = js.object()?;
    let projected = output.clone();
    let kind = match js.type_of(&value) {
        Type::Undefined => "missing",
        Type::Object if !js.is_array(&value)? => "object",
        _ => "invalid",
    };
    let facts = js.record_static(&[
        ("event", event),
        ("background", js.boolean(background)),
        ("kind", js.string(kind)),
    ])?;
    let api = hooks.api.clone();
    hooks.policy("hookValidate", facts, move |kind, input| {
        if js.equal(&kind, &js.string("read")) {
            return read_fields(js, &projected, &value, &input);
        }
        if js.equal(&kind, &js.string("cloneResult")) {
            let result = js.global_call("structuredClone", &[js.get_static(&projected, "updatedResult")?])?;
            js.set_static(&projected, "updatedResult", &result)?;
            return js.call_static(&api, "validateDetachedContent", &[result, js.string("updatedResult")]);
        }
        js.stringify(super::super::at(js, &projected, &input)?)?;
        Ok(js.null())
    })?;
    Ok(output)
}

fn read_fields<J: Js>(js: J, output: &J::Value, value: &J::Value, fields: &J::Value) -> JsResult<J> {
    let facts = js.object()?;
    let fields = js.elements(fields)?;
    let object = js.global_value("Object")?;
    for key in &fields {
        if js.truthy(&js.call_static(&object, "hasOwn", &[value.clone(), key.clone()])?) {
            set(js, output, key, super::super::at(js, value, key)?)?;
        }
    }
    for key in &fields {
        let value = super::super::at(js, output, key)?;
        match js.type_of(&value) {
            Type::Undefined => (),
            Type::String | Type::Boolean => set(js, &facts, key, value)?,
            _ => set(js, &facts, key, js.null())?,
        }
    }
    Ok(facts)
}

fn set<J: Js>(js: J, output: &J::Value, key: &J::Value, value: J::Value) -> JsResult<J, ()> {
    js.call_static(
        &js.global_value("Reflect")?,
        "set",
        &[output.clone(), key.clone(), value],
    )?;
    Ok(())
}

pub(super) fn same<J: Js>(js: J, left: J::Value, right: J::Value) -> JsResult<J, bool> {
    let object = js.global_value("Object")?;
    if js.truthy(&js.call_static(&object, "is", &[left.clone(), right.clone()])?) {
        return Ok(true);
    }
    if js.type_of(&left) != Type::Object || js.type_of(&right) != Type::Object {
        return Ok(false);
    }
    let proto = js.call_static(&object, "getPrototypeOf", std::slice::from_ref(&left))?;
    if !js.equal(
        &proto,
        &js.call_static(&object, "getPrototypeOf", std::slice::from_ref(&right))?,
    ) {
        return Ok(false);
    }
    let date = js.global_value("Date")?;
    if js.is_instance(&left, &date)? && js.is_instance(&right, &date)? {
        return Ok(js.truthy(&js.call_static(
            &object,
            "is",
            &[
                js.call_static(&left, "getTime", &[])?,
                js.call_static(&right, "getTime", &[])?,
            ],
        )?));
    }
    if js.is_array(&left)? && js.is_array(&right)? {
        if !js.equal(&js.get_static(&left, "length")?, &js.get_static(&right, "length")?) {
            return Ok(false);
        }
    } else if !js.equal(&proto, &js.get_static(&object, "prototype")?) && !js.nullish(&proto) {
        return Ok(false);
    }
    same_fields(js, &object, left, right)
}

fn same_fields<J: Js>(js: J, object: &J::Value, left: J::Value, right: J::Value) -> JsResult<J, bool> {
    let keys = js.call_static(object, "keys", std::slice::from_ref(&left))?;
    let others = js.call_static(object, "keys", std::slice::from_ref(&right))?;
    if !js.equal(&js.get_static(&keys, "length")?, &js.get_static(&others, "length")?) {
        return Ok(false);
    }
    for key in js.elements(&keys)? {
        if !js.truthy(&js.call_static(object, "hasOwn", &[right.clone(), key.clone()])?)
            || !same(
                js,
                super::super::at(js, &left, &key)?,
                super::super::at(js, &right, &key)?,
            )?
        {
            return Ok(false);
        }
    }
    Ok(true)
}

pub(super) fn error_info<J: Js>(hooks: &Hooks<J>, error: J::Value) -> JsResult<J> {
    let js = hooks.js;
    let code = hooks.api("errorCodeOf", std::slice::from_ref(&error))?;
    let message = if js.is_instance(&error, &js.global_value("Error")?)? {
        js.get_static(&error, "message")?
    } else {
        js.global_call("String", &[error])?
    };
    let result = js.record_static(&[("message", message)])?;
    if js.type_of(&code) == Type::String {
        js.define(&result, "code", &code)?;
    }
    Ok(result)
}
