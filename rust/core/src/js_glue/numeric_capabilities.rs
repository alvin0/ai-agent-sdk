//! Numeric model capabilities: declared catalog values, caller overrides and
//! the leaf policy's verdict, plus one callback field passed through as given.

use super::{Js, JsResult, Type};

pub(super) fn resolve<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let at = |index: &'static str| js.get_static(args, index);
    let (operation, catalog, overrides) = (at("0")?, at("1")?, at("2")?);
    let (callback, fallback, hooks) = (at("3")?, at("4")?, at("5")?);
    let state = js.object()?;
    let effect = {
        let (operation, overrides) = (operation.clone(), overrides.clone());
        js.function(move |[effect, key, _]| fact(js, (&catalog, &overrides, &state), &operation, (&effect, &key)))?
    };
    let result = js.call(&hooks, "leafPolicy", &[operation, js.null(), effect])?;
    let resolved = js.object()?;
    js.spread(&resolved, result)?;
    let name = js.call(&js.global_value("String")?, "call", &[js.undefined(), callback])?;
    let key = js.text(&name).unwrap_or_default();
    let given = js.opt_get(&overrides, &key)?;
    js.set(&resolved, &key, &if js.nullish(&given) { fallback } else { given })?;
    Ok(resolved)
}

fn fact<J: Js>(
    js: J,
    (catalog, overrides, state): (&J::Value, &J::Value, &J::Value),
    operation: &J::Value,
    (effect, key): (&J::Value, &J::Value),
) -> JsResult<J> {
    let name = js.text(key).unwrap_or_default();
    match js.text(effect).as_deref() {
        Some("capture") => {
            js.set_static(state, "declared", &js.get(catalog, &name)?)?;
            Ok(js.null())
        }
        Some("override") => number_fact(js, &js.opt_get(overrides, &name)?),
        Some("supported") => {
            let declared = js.get_static(state, "declared")?;
            Ok(js.boolean(js.text(&js.get_static(&declared, "state")?).as_deref() == Some("supported")))
        }
        Some("declared") => number_fact(js, &js.get_static(&js.get_static(state, "declared")?, "value")?),
        _ => {
            let effect = js.text(effect).unwrap_or_default();
            let operation = js.text(operation).unwrap_or_default();
            Err(js.error(
                "Error",
                &format!("Unknown capability effect '{effect}' for '{operation}'"),
            ))
        }
    }
}

/// Carry exceptional doubles through JSON without coercing other values.
fn number_fact<J: Js>(js: J, value: &J::Value) -> JsResult<J> {
    if js.type_of(value) != Type::Number {
        return Ok(js.null());
    }
    let number = js.numeric(value).unwrap_or(f64::NAN);
    if number == 0.0 && number.is_sign_negative() {
        return Ok(js.string("-0"));
    }
    if number.is_finite() {
        return Ok(value.clone());
    }
    js.call(&js.global_value("String")?, "call", &[js.undefined(), value.clone()])
}
