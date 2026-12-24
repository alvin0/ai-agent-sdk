//! Session image retention options: validation, identity-keyed resolution and the policy a run
//! captured. The facade's registries hold the caches; the default placeholder is created once.

use super::{Js, JsResult, Type, callback::callback_with};
use crate::{
    history::image_constants::{DEFAULT_IMAGE_RETENTION_PLACEHOLDER, MAX_IMAGE_RETENTION_KEEP_LATEST},
    run_engine::image_text,
};

const MAX_SAFE_INTEGER: f64 = 9_007_199_254_740_991.0;

pub(super) fn dispatch<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let action = js.text(&js.get(args, "0")?).unwrap_or_default();
    let registries = js.get(args, "1")?;
    let (first, second) = (js.get(args, "2")?, js.get(args, "3")?);
    match action.as_str() {
        "resolve" => resolve(js, &registries, first),
        "capture" => {
            let resolved = resolve(js, &registries, second)?;
            js.call(&js.get(&registries, "runs")?, "set", &[first, resolved])?;
            Ok(js.undefined())
        }
        "forRun" => {
            let runs = js.get(&registries, "runs")?;
            if js.truthy(&js.call(&runs, "has", std::slice::from_ref(&first))?) {
                js.call(&runs, "get", &[first])
            } else {
                resolve(js, &registries, second)
            }
        }
        _ => Err(js.error("TypeError", "Unknown image retention operation")),
    }
}

/// The frozen resolution of `input`, reused while the caller's object still resolves to it.
fn resolve<J: Js>(js: J, registries: &J::Value, input: J::Value) -> JsResult<J> {
    if js.is_undefined(&input) {
        return Ok(input);
    }
    if js.type_of(&input) != Type::Object {
        return Err(js.error("TypeError", "imageRetention must be an object"));
    }
    let resolved = js.get(registries, "resolved")?;
    let cached = js.call(&resolved, "get", std::slice::from_ref(&input))?;
    // The cache is keyed by object identity, so a caller that mutates its options object after
    // first use gets a freshly validated policy, not the stale one.
    if !js.is_undefined(&cached) && resolves_to(js, registries, &input, &cached)? {
        return Ok(cached);
    }
    validate(js, &input)?;
    let persist = js.get(&input, "persist")?;
    let placeholder = js.get(&input, "placeholder")?;
    let policy = js.record(&[
        ("keepLatest", js.get(&input, "keepLatest")?),
        (
            "persist",
            if js.nullish(&persist) {
                js.string("keep")
            } else {
                persist
            },
        ),
        (
            "placeholder",
            if js.nullish(&placeholder) {
                default_placeholder(js, registries)?
            } else {
                placeholder
            },
        ),
    ])?;
    let policy = js.call(&js.global_value("Object")?, "freeze", &[policy])?;
    js.call(&resolved, "set", &[input, policy.clone()])?;
    js.call(&resolved, "set", &[policy.clone(), policy.clone()])?;
    Ok(policy)
}

fn resolves_to<J: Js>(js: J, registries: &J::Value, input: &J::Value, resolved: &J::Value) -> JsResult<J, bool> {
    if js.equal(input, resolved) {
        return Ok(true);
    }
    if !js.equal(&js.get(input, "keepLatest")?, &js.get(resolved, "keepLatest")?) {
        return Ok(false);
    }
    let persist = js.get(input, "persist")?;
    let persist = if js.nullish(&persist) {
        js.string("keep")
    } else {
        persist
    };
    if !js.equal(&persist, &js.get(resolved, "persist")?) {
        return Ok(false);
    }
    let placeholder = js.get(input, "placeholder")?;
    let placeholder = if js.nullish(&placeholder) {
        default_placeholder(js, registries)?
    } else {
        placeholder
    };
    Ok(js.equal(&placeholder, &js.get(resolved, "placeholder")?))
}

fn validate<J: Js>(js: J, input: &J::Value) -> JsResult<J, ()> {
    let keep = js.get(input, "keepLatest")?;
    let count = js.numeric(&keep).filter(|_| js.type_of(&keep) == Type::Number);
    let valid = count.is_some_and(|count| count.fract() == 0.0 && count.abs() <= MAX_SAFE_INTEGER)
        && count.is_some_and(|count| (0.0..=MAX_IMAGE_RETENTION_KEEP_LATEST).contains(&count));
    if !valid {
        let message =
            format!("imageRetention.keepLatest must be an integer from 0 to {MAX_IMAGE_RETENTION_KEEP_LATEST}");
        return Err(js.error("RangeError", &message));
    }
    let persist = js.get(input, "persist")?;
    let known = js.equal(&persist, &js.string("keep")) || js.equal(&persist, &js.string("drop-pruned"));
    if !js.is_undefined(&persist) && !known {
        return Err(js.error("TypeError", "imageRetention.persist must be 'keep' or 'drop-pruned'"));
    }
    let placeholder = js.get(input, "placeholder")?;
    if !js.is_undefined(&placeholder) && js.type_of(&placeholder) != Type::Function {
        return Err(js.error("TypeError", "imageRetention.placeholder must be a function"));
    }
    Ok(())
}

/// The retention that the engine applies. An application's own placeholder
/// callback stays with the engine that gets its number.
pub(super) fn engine_images<J: Js>(js: J, policy: &J::Value, standard: &J::Value) -> JsResult<J> {
    let [keep, persist, factory] = js.read_slots(policy, ["keepLatest", "persist", "placeholder"])?;
    let placeholder = if js.type_of(&factory) != Type::Function || js.equal(&factory, standard) {
        js.undefined()
    } else {
        js.number(f64::from(image_text::register(renderer(js, policy)?)))
    };
    js.record_static(&[
        ("keepLatest", keep),
        ("dropPruned", js.boolean(js.equal(&persist, &js.string("drop-pruned")))),
        ("placeholder", placeholder),
    ])
}

/// The History or the session that configures a policy keeps it. The engine
/// does not: a callback that can reach its History would keep both forever.
fn renderer<J: Js>(js: J, policy: &J::Value) -> JsResult<J, impl Fn(&str) -> Option<String> + 'static> {
    let weak = js.type_of(&js.global_value("WeakRef")?) == Type::Function;
    let held = if weak {
        js.new_instance("WeakRef", std::slice::from_ref(policy))?
    } else {
        policy.clone()
    };
    Ok(move |info: &str| {
        js.nested(|| {
            let policy = if weak {
                js.call_static(&held, "deref", &[]).ok()?
            } else {
                held.clone()
            };
            render(js, &policy, info)
        })
    })
}

/// A callback that throws or returns something else gives no text.
fn render<J: Js>(js: J, policy: &J::Value, info: &str) -> Option<String> {
    let factory = js.opt_get_static(policy, "placeholder").ok()?;
    let info = js.freeze_object(js.parse(js.string(info)).ok()?).ok()?;
    let answer = js.invoke(&factory, policy, &[info]).ok()?;
    if js.type_of(&answer) == Type::String {
        return js.text(&answer);
    }
    let kind = js.opt_get_static(&answer, "type").ok()?;
    if !js.equal(&kind, &js.string("text")) {
        return None;
    }
    js.text(&js.get_static(&answer, "text").ok()?)
}

/// One shared default factory, so equal options resolve to the same placeholder identity.
fn default_placeholder<J: Js>(js: J, registries: &J::Value) -> JsResult<J> {
    let existing = js.get(registries, "defaultPlaceholder")?;
    if !js.is_undefined(&existing) {
        return Ok(existing);
    }
    let placeholder = callback_with(js, &js.undefined(), |js, _, _| {
        Ok(js.string(DEFAULT_IMAGE_RETENTION_PLACEHOLDER))
    })?;
    js.set(registries, "defaultPlaceholder", &placeholder)?;
    Ok(placeholder)
}
