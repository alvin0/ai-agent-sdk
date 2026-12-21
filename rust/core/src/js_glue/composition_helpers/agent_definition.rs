//! Runtime agent definitions: Rust owns authoring, cloning and binding policy through
//! `compositionOptions`; the effects here capture or resolve each host-owned field.

use super::super::{Js, JsResult, callback::callback_with};
use super::hook;

fn options<J: Js>(js: J, hooks: &J::Value, args: &[J::Value]) -> JsResult<J> {
    hook(js, hooks, "compositionOptions", args)
}

fn first<J: Js>(js: J, args: &[J::Value]) -> J::Value {
    args.first().cloned().unwrap_or_else(|| js.undefined())
}

/// An effect that forwards only its first argument to one hook, with fixed leading arguments.
fn unary<J: Js>(js: J, hooks: &J::Value, name: &'static str, leading: Vec<J::Value>) -> JsResult<J> {
    let state = js.record(&[("hooks", hooks.clone()), ("leading", js.array(&leading)?)])?;
    callback_with(js, &state, move |js, state, args| {
        let mut forwarded = js.elements(&js.get(&state, "leading")?)?;
        forwarded.push(first(js, args));
        hook(js, &js.get(&state, "hooks")?, name, &forwarded)
    })
}

/// `value => captureLifecycleHookOptions(value).lifecycleHooks`.
fn lifecycle_hooks<J: Js>(js: J, hooks: &J::Value) -> JsResult<J> {
    callback_with(js, hooks, |js, hooks, args| {
        js.get(
            &hook(js, &hooks, "captureLifecycleHookOptions", &[first(js, args)])?,
            "lifecycleHooks",
        )
    })
}

/// `defineRuntimeAgentDefinition(input)`.
pub(super) fn author<J: Js>(js: J, hooks: &J::Value, input: J::Value) -> JsResult<J> {
    let target = unary(js, hooks, "captureModelTarget", vec![])?;
    let target = callback_with(js, &target, |js, capture, args| {
        js.invoke(&capture, &js.undefined(), &[first(js, args), js.boolean(false)])
    })?;
    let bind = callback_with(js, hooks, |js, hooks, args| {
        let value = first(js, args);
        let receiver = args.get(1).cloned().unwrap_or_else(|| js.undefined());
        let provider = js.record(&[
            ("id", js.string("definition-author")),
            ("displayName", js.string("Definition author")),
            ("family", js.string("definition-author")),
            ("routes", js.array(&[js.get(&value, "provider")?])?),
            ("defaultModel", value),
        ])?;
        let selection = js.record(&[("providers", js.array(&[provider])?)])?;
        bind(js, &hooks, [receiver, selection, js.undefined(), js.boolean(true)])
    })?;
    let effects = js.record(&[
        ("target", target),
        ("bind", bind),
        ("lifecycleHooks", lifecycle_hooks(js, hooks)?),
    ])?;
    options(js, hooks, &[js.string("agentAuthor"), input, effects])
}

/// `cloneRuntimeAgentDefinition(source, overrides)`.
pub(super) fn clone<J: Js>(js: J, hooks: &J::Value, source: J::Value, overrides: J::Value) -> JsResult<J> {
    let define = callback_with(js, hooks, |js, hooks, args| author(js, &hooks, first(js, args)))?;
    let input = js.record(&[("source", source), ("overrides", overrides)])?;
    options(
        js,
        hooks,
        &[js.string("agentClone"), input, js.record(&[("define", define)])?],
    )
}

/// `bindRuntimeAgentDefinition(input, selection, provider, authoring)`.
pub(super) fn bind<J: Js>(
    js: J,
    hooks: &J::Value,
    [input, selection, provider, authoring]: [J::Value; 4],
) -> JsResult<J> {
    let direct = |name: &str| js.get(hooks, name);
    let effects = js.record(&[
        ("model", unary(js, hooks, "resolveAgentModel", vec![selection])?),
        ("effort", unary(js, hooks, "ReasoningEffortId", vec![])?),
        ("tools", direct("captureToolDefinitions")?),
        ("toolSources", direct("captureToolSources")?),
        ("nativeTools", direct("captureNativeTools")?),
        ("toolChoice", direct("captureToolChoice")?),
        ("memory", direct("captureMemoryBinding")?),
        ("skills", direct("captureRuntimeSkillSources")?),
        ("contextSections", direct("captureRuntimeContextSections")?),
        (
            "providerOptions",
            callback_with(js, hooks, |js, hooks, args| {
                provider_options(js, &hooks, first(js, args))
            })?,
        ),
        ("codeMode", direct("captureAgentCodeMode")?),
        ("boundCodeMode", unary(js, hooks, "bindCodeMode", vec![provider])?),
        ("legacy", unary(js, hooks, "defineAgent", vec![])?),
        (
            "assertIdentity",
            unary(js, hooks, "assertAgentIdentitySnapshot", vec![])?,
        ),
        ("lifecycleHooks", lifecycle_hooks(js, hooks)?),
    ])?;
    options(js, hooks, &[js.string("agentBind"), input, effects, authoring])
}

/// Provider options: own `headers` and `body`, captured as plain data.
fn provider_options<J: Js>(js: J, hooks: &J::Value, value: J::Value) -> JsResult<J> {
    if js.is_undefined(&value) {
        return Ok(js.undefined());
    }
    let source = hook(js, hooks, "objectValue", &[value])?;
    let headers = hook(
        js,
        hooks,
        "ownData",
        &[source.clone(), js.string("headers"), js.boolean(false)],
    )?;
    let body = hook(js, hooks, "ownData", &[source, js.string("body"), js.boolean(false)])?;
    let header_values = callback_with(js, hooks, |js, hooks, args| {
        let object = hook(js, &hooks, "objectValue", &[first(js, args)])?;
        js.call(&js.global_value("Object")?, "values", &[object])
    })?;
    let copy = callback_with(js, hooks, |js, hooks, args| {
        let object = hook(js, &hooks, "objectValue", &[first(js, args)])?;
        let copy = js.object()?;
        js.spread(&copy, object)?;
        Ok(copy)
    })?;
    let effects = js.record(&[("headerValues", header_values), ("copy", copy)])?;
    options(
        js,
        hooks,
        &[
            js.string("agentProviderOptions"),
            js.record(&[("headers", headers), ("body", body)])?,
            effects,
        ],
    )
}
