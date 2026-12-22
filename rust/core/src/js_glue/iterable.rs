use super::{Js, JsResult, Type};

pub(super) fn for_each<J: Js>(
    js: J,
    source: &J::Value,
    mut visit: impl FnMut(J::Value) -> JsResult<J, ()>,
) -> JsResult<J, ()> {
    for_each_until(js, source, |value| {
        visit(value)?;
        Ok(true)
    })
}

pub(super) fn for_each_until<J: Js>(
    js: J,
    source: &J::Value,
    visit: impl FnMut(J::Value) -> JsResult<J, bool>,
) -> JsResult<J, ()> {
    walk(js, source, None, visit)
}

pub(super) fn walk<J: Js>(
    js: J,
    source: &J::Value,
    label: Option<&str>,
    mut visit: impl FnMut(J::Value) -> JsResult<J, bool>,
) -> JsResult<J, ()> {
    let source_object = js.global_call("Object", std::slice::from_ref(source))?;
    let symbol = js.get_static(&js.global_value("Symbol")?, "iterator")?;
    let method = js.call_static(
        &js.global_value("Reflect")?,
        "get",
        &[source_object, symbol, source.clone()],
    )?;
    if let Some(label) = label
        && js.type_of(&method) != Type::Function
    {
        return Err(js.error("TypeError", &format!("{label} is not iterable")));
    }
    let iterator = js.invoke(&method, source, &[])?;
    check_object(js, &iterator)?;
    let next = js.get_static(&iterator, "next")?;
    loop {
        let result = js.invoke(&next, &iterator, &[])?;
        check_object(js, &result)?;
        if js.truthy(&js.get_static(&result, "done")?) {
            return Ok(());
        }
        match visit(js.get_static(&result, "value")?) {
            Ok(true) => {}
            Ok(false) => {
                let closed = js.opt_call(&iterator, "return", &[])?;
                if !js.is_undefined(&closed) {
                    check_object(js, &closed)?;
                }
                return Ok(());
            }
            Err(error) => {
                if let Err(close_error) = js.opt_call(&iterator, "return", &[]) {
                    let _ = js.caught(close_error);
                }
                return Err(error);
            }
        }
    }
}

pub(super) fn check_object<J: Js>(js: J, value: &J::Value) -> JsResult<J, ()> {
    if matches!(js.type_of(value), Type::Object | Type::Function) {
        Ok(())
    } else {
        // for...of names the offending primitive in its message.
        let shown = match js.text(value) {
            Some(text) => text,
            None => js
                .global_call("String", std::slice::from_ref(value))
                .ok()
                .and_then(|text| js.text(&text))
                .unwrap_or_default(),
        };
        Err(js.error("TypeError", &format!("Iterator result {shown} is not an object")))
    }
}

// Use the host's array constructor for the entire iterable. Wrapping the
// captured iterator method prevents Array.from from accepting array-like input.
pub(super) fn collect<J: Js>(js: J, source: &J::Value) -> JsResult<J> {
    let reflect = js.global_value("Reflect")?;
    let symbol = js.get_static(&js.global_value("Symbol")?, "iterator")?;
    let object = js.global_call("Object", std::slice::from_ref(source))?;
    let method = js.call_static(&reflect, "get", &[object, symbol.clone(), source.clone()])?;
    if js.type_of(&method) != Type::Function {
        return Err(js.error("TypeError", "Value is not iterable"));
    }
    let prototype = js.get_static(&js.global_value("Function")?, "prototype")?;
    let bind = js.get_static(&prototype, "bind")?;
    let bound = js.invoke(&bind, &method, std::slice::from_ref(source))?;
    let iterable = js.object()?;
    js.call_static(&reflect, "set", &[iterable.clone(), symbol, bound])?;
    js.call_static(&js.global_value("Array")?, "from", &[iterable])
}
