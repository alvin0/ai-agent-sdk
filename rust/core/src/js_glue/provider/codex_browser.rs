//! Codex browser OAuth helpers and the usage body/header parsers.

use crate::js_glue::{Js, JsResult, Type, callback::bind_callback, promise::promise};

pub(super) fn dispatch<J: Js>(js: J, action: &str, inputs: &J::Value, hooks: &J::Value) -> JsResult<J> {
    let input = |index: &'static str| js.get_static(inputs, index);
    match action {
        "browserAuthorization" => authorization(js, input("0")?, hooks.clone()),
        "browserCode" => {
            let params = callback_params(js, input("1")?)?;
            let param = |name: &str| js.call(&params, "get", &[js.string(name)]);
            let state = js.get(&input("0")?, "state")?;
            let facts = js.array(&[param("state")?, state, param("error")?, param("code")?])?;
            js.call(hooks, "policy", &[js.string("browserCallback"), facts])
        }
        "usageBody" => {
            let mut body = input("0")?;
            if js.nullish(&body) {
                body = js.null();
            }
            let effects = dates(js, &input("1")?)?;
            let usage = js.call(hooks, "policy", &[js.string("usageBody"), body, effects])?;
            deep_freeze(js, usage)
        }
        "usageHeaders" => usage_headers(js, &input("0")?, &input("1")?, hooks),
        _ => super::codex_image_tool::dispatch(js, action, inputs, hooks),
    }
}

fn authorization<J: Js>(js: J, options: J::Value, hooks: J::Value) -> JsResult<J> {
    promise(js, move |scope| async move {
        let issuer = js.call(&hooks, "issuerOf", std::slice::from_ref(&options))?;
        let input = js.record(&[
            ("redirectUri", js.get(&options, "redirectUri")?),
            (
                "clientId",
                js.call(&hooks, "clientIdOf", std::slice::from_ref(&options))?,
            ),
            ("workspaceId", js.get(&options, "workspaceId")?),
        ])?;
        let pending = js.call(&hooks, "task", &[js.string("codexBrowser"), input, js.object()?]);
        let result = scope.wait_result(pending).await?;
        let query = js.new_instance("URLSearchParams", &[js.get(&result, "query")?])?;
        let query = js.text(&js.call(&query, "toString", &[])?).unwrap_or_default();
        let issuer = js.text(&issuer).unwrap_or_default();
        let output = js.record(&[("url", js.string(&format!("{issuer}/oauth/authorize?{query}")))])?;
        let rest = js.object()?;
        js.copy_except(&rest, &result, &["query"])?;
        js.spread(&output, rest)?;
        js.call(&js.global_value("Object")?, "freeze", &[output])
    })
}

fn callback_params<J: Js>(js: J, callback: J::Value) -> JsResult<J> {
    if js.is_instance(&callback, &js.global_value("URLSearchParams")?)? {
        return Ok(callback);
    }
    if js.is_instance(&callback, &js.global_value("URL")?)? {
        return js.get(&callback, "searchParams");
    }
    let raw = js.text(&callback).unwrap_or_default();
    let text = raw.trim();
    // A full URL (as pasted from the address bar) or just its query string.
    if has_scheme(text) {
        return js.get(&js.new_instance("URL", &[js.string(text)])?, "searchParams");
    }
    let query = text.strip_prefix('?').unwrap_or(text);
    js.new_instance("URLSearchParams", &[js.string(query)])
}

/// `/^[a-z][a-z\d+.-]*:\/\//i`
fn has_scheme(text: &str) -> bool {
    let Some((scheme, _)) = text.split_once("://") else {
        return false;
    };
    let mut chars = scheme.chars();
    chars.next().is_some_and(|first| first.is_ascii_alphabetic())
        && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '.' | '-'))
}

fn dates<J: Js>(js: J, observed: &J::Value) -> JsResult<J> {
    let observed_at = bind_callback(js, observed, move |[observed, _, _]| {
        js.call(&observed, "toISOString", &[])
    })?;
    let parse = js.function(move |[value, _, _]| js.call(&js.global_value("Date")?, "parse", &[value]))?;
    let format = js.function(move |[value, _, _]| js.call(&js.new_instance("Date", &[value])?, "toISOString", &[]))?;
    js.record(&[
        ("observedAt", observed_at),
        ("parseDate", parse),
        ("formatDate", format),
    ])
}

/// Freezes a policy result and everything reachable through its own values.
fn deep_freeze<J: Js>(js: J, value: J::Value) -> JsResult<J> {
    if js.type_of(&value) != Type::Object {
        return Ok(value);
    }
    let object = js.global_value("Object")?;
    let children = js.call(&object, "values", std::slice::from_ref(&value))?;
    for child in js.elements(&children)? {
        deep_freeze(js, child)?;
    }
    js.call(&object, "freeze", &[value])
}

fn header_reader<J: Js>(js: J, headers: &J::Value) -> JsResult<J> {
    if js.type_of(&js.get(headers, "get")?) == Type::Function {
        return bind_callback(js, headers, move |[headers, name, _]| {
            let value = js.call(&headers, "get", &[name])?;
            Ok(if js.nullish(&value) { js.undefined() } else { value })
        });
    }
    let lowered = js.new_instance("Map", &[])?;
    let entries = js.call(&js.global_value("Object")?, "entries", std::slice::from_ref(headers))?;
    for entry in js.elements(&entries)? {
        let key = js.call(&js.get_static(&entry, "0")?, "toLowerCase", &[])?;
        js.call(&lowered, "set", &[key, js.get_static(&entry, "1")?])?;
    }
    bind_callback(js, &lowered, move |[lowered, name, _]| {
        js.call(&lowered, "get", &[name])
    })
}

fn usage_headers<J: Js>(js: J, headers: &J::Value, observed: &J::Value, hooks: &J::Value) -> JsResult<J> {
    let header = header_reader(js, headers)?;
    let number = bind_callback(js, &header, move |[header, name, _]| {
        let value = js.invoke(&header, &js.undefined(), &[name])?;
        if js.is_undefined(&value) || js.text(&value).unwrap_or_default().trim().is_empty() {
            return Ok(js.null());
        }
        js.invoke(&js.global_value("Number")?, &js.undefined(), &[value])
    })?;
    let effects = dates(js, observed)?;
    js.set(&effects, "header", &header)?;
    js.set(&effects, "headerNumber", &number)?;
    let output = js.call(hooks, "policy", &[js.string("usageHeaders"), js.null(), effects])?;
    let output = deep_freeze(js, output)?;
    Ok(if js.nullish(&output) { js.undefined() } else { output })
}
