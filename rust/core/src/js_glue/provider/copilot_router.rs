//! The synchronous Copilot policies the facades forward: the per-model endpoint
//! router, the credential requirement, the exchange predicate and its headers.

use super::values::freeze;
use crate::js_glue::{Js, JsResult, Type, callback::bind_shared};

pub(super) fn dispatch<J: Js>(js: J, action: &str, inputs: &J::Value, hooks: &J::Value) -> JsResult<J> {
    let input = |index: &'static str| js.get_static(inputs, index);
    match action {
        "router" => router(js, &input("0")?, hooks),
        "requireGitHubToken" => require_token(js, &input("0")?, input("1")?, hooks),
        "shouldExchange" => should_exchange(js, [input("0")?, input("1")?, input("2")?], hooks),
        "exchangeHeaders" => exchange_headers(js, &input("0")?, input("1")?),
        _ => super::copilot_support::dispatch(js, action, inputs, hooks),
    }
}

fn router<J: Js>(js: J, options: &J::Value, hooks: &J::Value) -> JsResult<J> {
    let object = js.global_value("Object")?;
    let mut overrides = js.get_static(options, "overrides")?;
    if js.nullish(&overrides) {
        overrides = js.object()?;
    }
    let entries = js.call_static(&object, "entries", &[overrides])?;
    // Preserve keys for the core validator. JSON would drop undefined entries or invoke toJSON.
    for entry in js.elements(&entries)? {
        if js.type_of(&js.get_static(&entry, "1")?) != Type::String {
            js.set_static(&entry, "1", &js.null())?;
        }
    }
    let overrides = js.call_static(&object, "fromEntries", &[entries])?;
    let mut prefixes = js.get_static(options, "prefixes")?;
    if js.nullish(&prefixes) {
        prefixes = js.get_static(hooks, "COPILOT_RESPONSES_MODEL_PREFIXES")?;
    }
    let input = js.record_static(&[("overrides", overrides), ("prefixes", prefixes)])?;
    let settings = super::copilot_runtime::policy((js, hooks), "router", [input, js.undefined()], None)?;
    let state = js.record_static(&[
        ("settings", settings),
        ("decisions", js.new_instance("Map", &[])?),
        ("hooks", hooks.clone()),
    ])?;
    let decide = bind_shared(js, "copilot.decide", &state, |js, [state, model, _]| {
        let known = js.call(
            &js.get_static(&state, "decisions")?,
            "get",
            std::slice::from_ref(&model),
        )?;
        if js.nullish(&known) {
            resolve(js, &state, model, js.undefined())
        } else {
            Ok(known)
        }
    })?;
    let learn = bind_shared(js, "copilot.learn", &state, |js, [state, models, _]| {
        let decisions = js.get_static(&state, "decisions")?;
        for entry in js.elements(&models)? {
            let model = js.get(&js.get_static(&entry, "model")?, "id")?;
            if !js.truthy(&js.call_static(&decisions, "has", std::slice::from_ref(&model))?) {
                resolve(js, &state, model, js.get_static(&entry, "declaredEndpoint")?)?;
            }
        }
        Ok(js.undefined())
    })?;
    let snapshot = bind_shared(js, "copilot.snapshot", &state, |js, [state, _, _]| {
        let values = js.call(&js.get_static(&state, "decisions")?, "values", &[])?;
        freeze(js, js.call(&js.global_value("Array")?, "from", &[values])?)
    })?;
    freeze(
        js,
        js.record_static(&[("decide", decide), ("learn", learn), ("snapshot", snapshot)])?,
    )
}

/// Decide once: a model id keeps its first decision for the router's lifetime.
fn resolve<J: Js>(js: J, state: &J::Value, model: J::Value, declared: J::Value) -> JsResult<J> {
    let input = js.record_static(&[
        ("model", model.clone()),
        ("declared", declared),
        ("settings", js.get_static(state, "settings")?),
    ])?;
    let hooks = js.get_static(state, "hooks")?;
    let decision = freeze(
        js,
        super::copilot_runtime::policy((js, &hooks), "route", [input, js.undefined()], None)?,
    )?;
    js.call(&js.get_static(state, "decisions")?, "set", &[model, decision.clone()])?;
    Ok(decision)
}

pub(super) fn require_token<J: Js>(js: J, file: &J::Value, label: J::Value, hooks: &J::Value) -> JsResult<J> {
    let github = js.opt_get_static(file, "github")?;
    let token = js.opt_get_static(&github, "token")?;
    // The type and length checks are separate observable reads. Keep
    // both and never serialize the credential into a policy packet.
    if js.type_of(&token) == Type::String
        && !js.equal(
            &js.get_static(&js.get_static(&github, "token")?, "length")?,
            &js.number(0.0),
        )
    {
        return Ok(github);
    }
    let token = js.undefined();
    let input = js.record_static(&[("token", token), ("label", label)])?;
    js.call_static(hooks, "copilotPolicy", &[js.string("credential"), input])?;
    Ok(github)
}

fn should_exchange<J: Js>(js: J, [api, now, margin]: [J::Value; 3], hooks: &J::Value) -> JsResult<J> {
    let encode = |value: J::Value| js.call_static(hooks, "encodeNumber", &[value]);
    let api = if js.is_undefined(&api) {
        js.undefined()
    } else {
        js.record_static(&[
            ("expiresAtMs", encode(js.get_static(&api, "expiresAtMs")?)?),
            ("refreshInSeconds", encode(js.get_static(&api, "refreshInSeconds")?)?),
        ])?
    };
    let input = js.record_static(&[("api", api), ("now", encode(now)?), ("marginMs", encode(margin)?)])?;
    js.call_static(hooks, "copilotPolicy", &[js.string("shouldExchange"), input])
}

pub(super) fn exchange_headers<J: Js>(js: J, github: &J::Value, overrides: J::Value) -> JsResult<J> {
    let bearer = js.call(&js.string("Bearer "), "concat", &[js.get_static(github, "token")?])?;
    let header = |key, default| {
        let value = js.opt_get_static(&overrides, key)?;
        Ok(if js.nullish(&value) { js.string(default) } else { value })
    };
    let editor = header("editorVersion", crate::provider_copilot::EDITOR)?;
    let plugin = header("editorPluginVersion", crate::provider_copilot::PLUGIN)?;
    let fields =
        crate::provider_copilot::tokens::exchange_headers(bearer, editor, plugin, js.string("application/json"));
    js.record_static(&fields)
}

/// Only the private, observer-free dual protocol uses this handle. Its
/// decisions never escape, so retain the catalog facts without JS roots.
/// A first decision made before discovery must win over subsequent learns.
pub(super) fn private<J: Js>(js: J) -> JsResult<J> {
    use crate::provider_copilot::routing;
    use std::{cell::RefCell, rc::Rc};
    let settings = routing::router(&serde_json::Value::Null)
        .map_err(|_| js.error("Error", "Invalid built-in Copilot routing defaults"))?;
    let catalog = Rc::new(RefCell::new(crate::provider_copilot::selection::Declarations::default()));
    let learned = Rc::clone(&catalog);
    let learn = js.function(move |[models, _, _]| {
        for entry in js.elements(&models)? {
            let id = js.get_static(&js.get_static(&entry, "model")?, "id")?;
            let endpoint = js.text(&js.get_static(&entry, "declaredEndpoint")?);
            if let Some(key) = js.text(&id) {
                learned.borrow_mut().learn(key, endpoint);
            }
        }
        Ok(js.undefined())
    })?;
    let decide = js.function(move |[model, _, _]| {
        let key = js.text(&model).unwrap_or_default();
        let declared = catalog.borrow_mut().lookup(&key);
        let decision = routing::route(&serde_json::json!({"model":key,"settings":settings,"declared":declared}));
        super::values::js_value(js, &decision)
    })?;
    js.record_static(&[("decide", decide), ("learn", learn)])
}
