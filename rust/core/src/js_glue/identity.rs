use super::{Js, JsResult};

pub(super) fn conflict<J: Js>(js: J, identities: &J::Value) -> JsResult<J> {
    let keys = js.call(identities, "values", &[])?;
    let len = js
        .numeric(&js.get(identities, "length")?)
        .filter(|len| len.is_finite() && len.fract() == 0.0)
        .unwrap_or_default();
    if len <= 1.0 {
        if len == 1.0 {
            js.get(&js.call(&keys, "next", &[])?, "value")?;
        }
        return Ok(js.null());
    }
    let seen = js.new_instance("Map", &[])?;
    let positions = std::iter::successors(Some(0.0), |n| Some(n + 1.0)).take_while(|i| *i < len);
    let conflict = crate::leaf::errors::first_repeat(positions.map(|i| (i, ())), |(), index| -> JsResult<J, _> {
        let key = js.get(&js.call(&keys, "next", &[])?, "value")?;
        // The handle table gave each negative zero its own identity.
        if js
            .numeric(&key)
            .is_some_and(|value| value == 0.0 && value.is_sign_negative())
        {
            return Ok(None);
        }
        let first = js.call(&seen, "get", std::slice::from_ref(&key))?;
        if !js.is_undefined(&first) {
            return Ok(Some(first));
        }
        js.call(&seen, "set", &[key, js.number(index)])?;
        Ok(None)
    })?;
    match conflict {
        Some((first, index)) => js.array(&[first, js.number(index)]),
        None => Ok(js.null()),
    }
}
