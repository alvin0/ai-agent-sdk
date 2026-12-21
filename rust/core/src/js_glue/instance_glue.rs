//! Instance glue for generated classes: `[action, this, [params], extra]`. Constructors set the
//! instance fields in declaration order; other members delegate to `this[extra][action](...)`,
//! or to `this[action](...)` when `extra` is empty and `this` is already the target.

mod lifecycle;
mod staging;

use super::{Js, JsResult};

pub(super) fn dispatch<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let action = js.text(&js.get(args, "0")?).unwrap_or_default();
    let instance = js.get(args, "1")?;
    let params = js.elements(&js.get(args, "2")?)?;
    let extra = js.get(args, "3")?;
    match action.as_str() {
        "sessionTracker" => js.call(&extra, "createHookSessionTracker", &[]),
        "sessionLifecycle" => session_lifecycle(js, &instance, params, &extra),
        "stagingInit" => staging::init(js, &instance, params, &extra),
        "stagingStage" => staging::stage(js, &instance, params, &extra),
        "lifecycleRegistry" => lifecycle::registry(js, &instance, params, &extra),
        "lifecycleScope" => lifecycle::scope(js, &instance, params, &extra),
        "synthesisGuard" => synthesis_guard(js, &instance, params, &extra),
        "property" | "optionalCall" | "assign" => member(js, (action.as_str(), &instance), params, &extra),
        method => {
            let field = js.text(&extra).unwrap_or_default();
            if field == "sessionHost" {
                return js.call(
                    &js.get(&instance, "host")?,
                    "invoke",
                    &[js.string(method), js.array(&params)?],
                );
            }
            let target = if field.is_empty() {
                instance
            } else {
                js.get(&instance, &field)?
            };
            js.call(&target, method, &params)
        }
    }
}

/// `SessionLifecycle`: `registry`, `scope`, `host` and `source` exist before the host is made.
fn session_lifecycle<J: Js>(js: J, instance: &J::Value, params: Vec<J::Value>, hooks: &J::Value) -> JsResult<J> {
    for field in ["registry", "scope", "host", "source"] {
        js.set(instance, field, &js.undefined())?;
    }
    let session = params.into_iter().next().unwrap_or_else(|| js.undefined());
    let host = js.call(hooks, "createHookSessionHost", &[instance.clone(), session])?;
    js.set(instance, "host", &host)?;
    js.set(instance, "registry", &js.get(&js.get(instance, "host")?, "registry")?)?;
    Ok(js.undefined())
}

/// `ManagedSynthesisGuard`: `guard` exists before `limit`; the runtime guard is made last.
fn synthesis_guard<J: Js>(js: J, instance: &J::Value, params: Vec<J::Value>, hooks: &J::Value) -> JsResult<J> {
    let mut params = params.into_iter();
    let revision = params.next().unwrap_or_else(|| js.undefined());
    let limit = params.next().unwrap_or_else(|| js.undefined());
    js.set(instance, "guard", &js.undefined())?;
    js.set(instance, "limit", &limit)?;
    let guard = js.get(&js.call(hooks, "requireTeamRuntime", &[])?, "TeamSynthesisGuard")?;
    js.set(instance, "guard", &js.construct(&guard, &[revision, limit])?)?;
    Ok(js.undefined())
}

/// `this[field][name]`, `this[field][name]?.()`, or `this[field] = value`.
fn member<J: Js>(js: J, (action, instance): (&str, &J::Value), params: Vec<J::Value>, extra: &J::Value) -> JsResult<J> {
    let field = js.text(extra).unwrap_or_default();
    let first = params.into_iter().next().unwrap_or_else(|| js.undefined());
    if action == "assign" {
        js.set(instance, &field, &first)?;
        return Ok(js.undefined());
    }
    let target = js.get(instance, &field)?;
    let name = js.text(&first).unwrap_or_default();
    if action == "property" {
        js.get(&target, &name)
    } else {
        js.opt_call(&target, &name, &[])
    }
}
