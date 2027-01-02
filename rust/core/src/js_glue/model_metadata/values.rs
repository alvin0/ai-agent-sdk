use crate::js_glue::{Js, JsResult, Type};
use std::cmp::Ordering;

pub(super) fn nullish<J: Js>(js: J, first: J::Value, fallback: impl FnOnce() -> JsResult<J>) -> JsResult<J> {
    crate::agent_definition::inherit::field((!js.nullish(&first)).then_some(Ok(first)), fallback)
}

pub(super) fn positive_length<J: Js>(js: J, value: &J::Value) -> JsResult<J, bool> {
    if js.type_of(value) == Type::String {
        return Ok(!js.equal(value, &js.string("")));
    }
    Ok(compare(js, js.get_static(value, "length")?, js.number(0.0))? == Some(Ordering::Greater))
}

pub(in crate::js_glue) fn number<J: Js>(js: J, value: J::Value) -> JsResult<J, f64> {
    if let Some(number) = js.numeric(&value) {
        return Ok(number);
    }
    // A float typed array applies ToNumber, including the TypeError for BigInt.
    let coercion = js.new_instance("Float64Array", &[js.array(&[value])?])?;
    Ok(js.numeric(&js.get_static(&coercion, "0")?).unwrap_or(f64::NAN))
}

fn symbolic<J: Js>(js: J, receiver: &J::Value, key: &'static str) -> JsResult<J> {
    let object = js.global_call("Object", std::slice::from_ref(receiver))?;
    let symbol = js.get(&js.global_value("Symbol")?, key)?;
    js.call(&js.global_value("Reflect")?, "get", &[object, symbol, receiver.clone()])
}

pub(in crate::js_glue) fn array_copy<J: Js>(js: J, source: J::Value) -> JsResult<J> {
    if js.nullish(&source) {
        return Err(js.error("TypeError", "Value is not iterable"));
    }
    let iterator = js.invoke(&symbolic(js, &source, "iterator")?, &source, &[])?;
    if !is_object(js, &iterator) {
        return Err(js.error("TypeError", "Iterator result is not an object"));
    }
    let object = js.global_value("Object")?;
    // The bound Object constructor returns the captured iterator unchanged.
    // Array.from then consumes it using the original next method.
    let resume = js.bind_private(&object, &[js.undefined(), iterator])?;
    let iterable = js.object()?;
    let key = js.iterator_key(false)?;
    js.call_static(&js.global_value("Reflect")?, "set", &[iterable.clone(), key, resume])?;
    js.call_static(&js.global_value("Array")?, "from", &[iterable])
}

fn is_object<J: Js>(js: J, value: &J::Value) -> bool {
    matches!(js.type_of(value), Type::Object | Type::Function)
}

fn primitive<J: Js>(js: J, value: J::Value) -> JsResult<J> {
    if !is_object(js, &value) {
        return Ok(value);
    }
    let convert = symbolic(js, &value, "toPrimitive")?;
    if !js.nullish(&convert) {
        let result = js.invoke(&convert, &value, &[js.string("number")])?;
        if !is_object(js, &result) {
            return Ok(result);
        }
    } else {
        for name in ["valueOf", "toString"] {
            let method = js.get(&value, name)?;
            if js.type_of(&method) != Type::Function {
                continue;
            }
            let result = js.invoke(&method, &value, &[])?;
            if !is_object(js, &result) {
                return Ok(result);
            }
        }
    }
    Err(js.error("TypeError", "Cannot convert object to primitive value"))
}

fn is_bigint<J: Js>(js: J, value: &J::Value) -> JsResult<J, bool> {
    if js.type_of(value) != Type::Other {
        return Ok(false);
    }
    Ok(js
        .call(&js.global_value("BigInt")?, "asIntN", &[js.number(0.0), value.clone()])
        .is_ok())
}

pub(in crate::js_glue) fn compare<J: Js>(js: J, left: J::Value, right: J::Value) -> JsResult<J, Option<Ordering>> {
    if let (Some(left), Some(right)) = (js.numeric(&left), js.numeric(&right)) {
        return Ok(left.partial_cmp(&right));
    }
    let left = primitive(js, left)?;
    let right = primitive(js, right)?;
    let left_string = js.type_of(&left) == Type::String;
    let right_string = js.type_of(&right) == Type::String;
    if left_string && right_string {
        return string_order(js, left, right).map(Some);
    }
    if is_bigint(js, &left)? {
        return big_order(js, left, right, right_string);
    }
    if is_bigint(js, &right)? {
        return big_order(js, right, left, left_string).map(|order| order.map(Ordering::reverse));
    }
    Ok(number(js, left)?.partial_cmp(&number(js, right)?))
}

fn string_order<J: Js>(js: J, left: J::Value, right: J::Value) -> JsResult<J, Ordering> {
    if js.equal(&left, &right) {
        return Ok(Ordering::Equal);
    }
    // JavaScript's default array ordering compares UTF-16 code units.
    let sorted = js.call(&js.array(&[left.clone(), right])?, "sort", &[])?;
    Ok(if js.equal(&left, &js.get_static(&sorted, "0")?) {
        Ordering::Less
    } else {
        Ordering::Greater
    })
}

fn big_order<J: Js>(js: J, integer: J::Value, other: J::Value, string: bool) -> JsResult<J, Option<Ordering>> {
    if string {
        let Ok(other) = js.global_call("BigInt", &[other]) else {
            return Ok(None);
        };
        return integers(js, &integer, &other).map(Some);
    }
    if is_bigint(js, &other)? {
        return integers(js, &integer, &other).map(Some);
    }
    let value = number(js, other)?;
    if !value.is_finite() {
        return Ok(0.0_f64.partial_cmp(&value));
    }
    let floor = js.global_call("BigInt", &[js.number(value.floor())])?;
    let order = integers(js, &integer, &floor)?;
    Ok(Some(if order == Ordering::Equal && value.fract() != 0.0 {
        Ordering::Less
    } else {
        order
    }))
}

fn integers<J: Js>(js: J, left: &J::Value, right: &J::Value) -> JsResult<J, Ordering> {
    let magnitude = |value| -> JsResult<J, String> {
        let value = js.global_call("String", std::slice::from_ref(value))?;
        Ok(js.text(&value).unwrap_or_default())
    };
    let left = magnitude(left)?;
    let right = magnitude(right)?;
    let (left_negative, right_negative) = (left.starts_with('-'), right.starts_with('-'));
    if left_negative != right_negative {
        return Ok(right_negative.cmp(&left_negative));
    }
    let order = left.len().cmp(&right.len()).then_with(|| left.cmp(&right));
    Ok(if left_negative { order.reverse() } else { order })
}
