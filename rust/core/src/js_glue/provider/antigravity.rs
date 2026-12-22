use super::{
    generation::{default, routes},
    values::freeze,
};
use crate::js_glue::{Js, JsResult, Type, callback::callback_with, promise::promise};
use std::{cell::RefCell, rc::Rc, slice::from_ref};

pub(super) fn dispatch<J: Js>(js: J, method: &str, options: J::Value, hooks: J::Value) -> JsResult<J> {
    match method {
        "antigravityBind" => bind(js, options, hooks),
        "antigravityAdapter" => construct(js, &hooks, options),
        _ => plugin(js, &hooks, options),
    }
}

fn construct<J: Js>(js: J, hooks: &J::Value, options: J::Value) -> JsResult<J> {
    let copy = js.object()?;
    js.spread(&copy, options)?;
    js.construct(&js.get(hooks, "AntigravityAdapter")?, &[copy])
}

fn policy<J: Js>(js: J, hooks: &J::Value, method: &str, [input, effects]: [J::Value; 2]) -> JsResult<J> {
    js.call(
        &js.call(hooks, "rust", &[])?,
        "policy",
        &[js.string(method), input, effects],
    )
}

fn plugin<J: Js>(js: J, hooks: &J::Value, options: J::Value) -> JsResult<J> {
    let id = default(js, js.get(&options, "id")?, || Ok(js.string("antigravity")))?;
    let routes = routes(js, &options, &id)?;
    let mut model = js.get(&options, "defaultModel")?;
    if js.type_of(&model) == Type::String {
        let input = js.record(&[
            ("name", js.string("Antigravity")),
            ("model", model),
            ("routes", routes.clone()),
        ])?;
        model = policy(js, hooks, "antigravity.defaultModel", [input, js.undefined()])?;
    }
    let adapter = construct(js, hooks, options)?;
    let setup = callback_with(js, &adapter, |js, adapter, args| {
        let registrar = args.first().cloned().unwrap_or_else(|| js.undefined());
        let remove = js.call(&registrar, "registerAdapter", &[adapter])?;
        callback_with(js, &remove, |js, remove, _| {
            js.invoke(&remove, &js.undefined(), &[])?;
            Ok(js.undefined())
        })
    })?;
    let config = js.record(&[
        ("id", id),
        ("routes", routes),
        ("family", js.string("antigravity")),
        ("displayName", js.string("Antigravity")),
        ("setup", setup),
    ])?;
    if !js.is_undefined(&model) {
        js.define(&config, "defaultModel", &model)?;
    }
    js.call(hooks, "defineModelProviderPlugin", &[config])
}

fn capture_store<J: Js>(js: J, hooks: &J::Value, store: J::Value) -> JsResult<J> {
    let methods = js.object()?;
    let state = methods.clone();
    let original = store.clone();
    let descriptor = js.function(move |[key, _, _]| store_descriptor(js, &original, &state, key))?;
    let effects = js.record(&[("descriptor", descriptor)])?;
    let identity = policy(
        js,
        hooks,
        "antigravity.captureStore",
        [js.boolean(js.type_of(&store) == Type::Object), effects],
    )?;
    let result = js.record(&[
        ("kind", js.string("credential-store")),
        ("apiVersion", js.number(1.)),
        ("id", js.get(&identity, "id")?),
        ("label", js.get(&identity, "label")?),
    ])?;
    for name in ["read", "commit"] {
        let read = js.get(&methods, name)?;
        let receiver = store.clone();
        let bound = js.function(move |[one, two, _]| {
            if name == "read" {
                js.invoke(&read, &receiver, &[one])
            } else {
                js.invoke(&read, &receiver, &[one, two])
            }
        })?;
        js.define(&result, name, &bound)?;
    }
    freeze(js, result)
}

fn store_descriptor<J: Js>(js: J, store: &J::Value, methods: &J::Value, key: J::Value) -> JsResult<J> {
    let object = js.global_value("Object")?;
    let mut owner = store.clone();
    while !js.nullish(&owner) {
        let descriptor = js.call(&object, "getOwnPropertyDescriptor", &[owner.clone(), key.clone()])?;
        if js.is_undefined(&descriptor) {
            owner = js.call(&object, "getPrototypeOf", &[owner])?;
            continue;
        }
        if !js.has(&descriptor, "value")? {
            return Err(js.error("TypeError", "Antigravity credential store must not use accessors"));
        }
        let value = js.get(&descriptor, "value")?;
        if let Some(name @ ("read" | "commit")) = js.text(&key).as_deref() {
            js.set(methods, name, &value)?;
            return Ok(js.boolean(js.type_of(&value) == Type::Function));
        }
        return Ok(value);
    }
    Ok(js.null())
}

fn bind<J: Js>(js: J, options: J::Value, hooks: J::Value) -> JsResult<J> {
    let response = js.get(&options, "responseLogger")?;
    let endpoint = js.record(&[
        ("baseUrl", js.get(&options, "baseUrl")?),
        ("allowInsecureHttp", js.get(&options, "allowInsecureHttp")?),
    ])?;
    let base = policy(js, &hooks, "antigravity.baseUrl", [endpoint, js.undefined()])?;
    let store = capture_store(js, &hooks, js.get(&options, "authStore")?)?;
    let credentials = js.call(&hooks, "createAntigravityCredentialResolver", &[store, options.clone()])?;
    let runtime = js.record(&[
        ("options", options),
        ("hooks", hooks),
        ("base", base),
        ("credentials", credentials),
    ])?;
    let connect = callback_with(js, &runtime, |js, state, args| {
        let arg = |index| args.get(index).cloned().unwrap_or_else(|| js.undefined());
        let [provider, signal, context, model] = [arg(0), arg(1), arg(2), arg(3)];
        promise(js, |scope| async move {
            connect(js, &scope, state, [provider, signal, context, model]).await
        })
    })?;
    let build = callback_with(js, &runtime, |js, state, args| {
        let request = args.first().cloned().unwrap_or_else(|| js.undefined());
        build_body(js, &js.get(&state, "hooks")?, &request)
    })?;
    let request = callback_with(js, &runtime, |js, state, args| {
        js.opt_call(&js.get(&state, "options")?, "requestLogger", args)
    })?;
    js.record(&[
        ("connect", connect),
        ("buildBody", build),
        ("request", request),
        ("response", response),
    ])
}

async fn connect<J: Js>(
    js: J,
    scope: &crate::js_glue::promise::Scope<J>,
    state: J::Value,
    [provider, signal, context, model]: [J::Value; 4],
) -> JsResult<J> {
    let hooks = js.get(&state, "hooks")?;
    let options = js.get(&state, "options")?;
    let session = js.opt_get(&js.opt_get(&context, "correlation")?, "sessionId")?;
    let input = js.record(&[("model", model), ("sessionId", session)])?;
    let signal = super::fuse(js, &[signal, js.get(&options, "signal")?])?;
    let config = js.object()?;
    js.spread(&config, options.clone())?;
    js.set(&config, "signal", &signal)?;
    let receiver = js.record(&[("provider", provider), ("context", context), ("state", state.clone())])?;
    let values = Rc::new(RefCell::new((js.object()?, js.array(&[])?)));
    let callbacks = connection_effects(js, &receiver, &values)?;
    let reply = scope
        .wait_result(js.call(&hooks, "task", &[js.string("connect"), input, config, callbacks]))
        .await?;
    let result = js.object()?;
    js.spread(&result, options)?;
    let (custom_headers, models) = values.borrow().clone();
    for (key, value) in [
        ("baseUrl", js.get(&state, "base")?),
        ("models", models),
        ("projectId", js.get(&reply, "projectId")?),
        ("sessionId", js.get(&reply, "sessionId")?),
        (
            "retryPolicy",
            js.call(
                &hooks,
                "resolveRetryPolicy",
                &[js.undefined(), js.string("Antigravity.retryPolicy")],
            )?,
        ),
        ("streamIdleTimeoutMs", js.get(&reply, "streamIdleTimeoutMs")?),
    ] {
        js.set(&result, key, &value)?;
    }
    js.spread(&result, js.get(&reply, "streamLimits")?)?;
    js.set(&result, "endpointHeaders", &custom_headers)?;
    js.set(&result, "headers", &js.get(&reply, "headers")?)?;
    Ok(result)
}

type ConnectionValues<J> = Rc<RefCell<(<J as Js>::Value, <J as Js>::Value)>>;

fn connection_effects<J: Js>(js: J, receiver: &J::Value, values: &ConnectionValues<J>) -> JsResult<J> {
    let captured = Rc::clone(values);
    let headers = callback_with(js, receiver, move |js, receiver, _| {
        let context = js.get(&receiver, "context")?;
        let provider = js.get(&receiver, "provider")?;
        let hooks = js.get(&js.get(&receiver, "state")?, "hooks")?;
        let raw = js.opt_get(&js.opt_get(&context, "providerOptions")?, "headers")?;
        let resolve = js.call(&hooks, "endpointHeaders", &[raw])?;
        let headers = js.invoke(&resolve, &js.undefined(), &[js.record(&[("provider", provider)])?])?;
        captured.borrow_mut().0 = headers;
        Ok(js.undefined())
    })?;
    let credentials = callback_with(js, receiver, |js, receiver, args| {
        let signal = args.get(1).cloned().unwrap_or_else(|| js.undefined());
        let context = js.get(&receiver, "context")?;
        let provider = js.get(&receiver, "provider")?;
        let state = js.get(&receiver, "state")?;
        let hooks = js.get(&state, "hooks")?;
        let data = js.array(&[state, context.clone(), signal])?;
        let resolve = callback_with(js, &data, |js, data, _| {
            let state = js.get(&data, "0")?;
            let hooks = js.get(&state, "hooks")?;
            let logger = default(js, js.opt_get(&js.get(&data, "1")?, "logger")?, || {
                js.get(&hooks, "NULL_LOGGER")
            })?;
            let operation = js.record(&[("signal", js.get(&data, "2")?), ("logger", logger)])?;
            js.invoke(&js.get(&state, "credentials")?, &js.undefined(), &[operation])
        })?;
        js.call(
            &hooks,
            "observeCredentialOperation",
            &[context, provider, js.string("resolve"), resolve],
        )
    })?;
    let captured = Rc::clone(values);
    let catalog = callback_with(js, receiver, move |js, receiver, args| {
        let file = args.first().cloned().unwrap_or_else(|| js.undefined());
        let signal = args.get(1).cloned().unwrap_or_else(|| js.undefined());
        let captured = Rc::clone(&captured);
        promise(js, |scope| async move {
            let models = catalog(js, &scope, &receiver, (&file, signal)).await?;
            captured.borrow_mut().1 = models.clone();
            Ok(models)
        })
    })?;
    js.record(&[("headers", headers), ("credentials", credentials), ("catalog", catalog)])
}

async fn catalog<J: Js>(
    js: J,
    scope: &crate::js_glue::promise::Scope<J>,
    receiver: &J::Value,
    (file, signal): (&J::Value, J::Value),
) -> JsResult<J> {
    let state = js.get(receiver, "state")?;
    let options = js.get(&state, "options")?;
    let hooks = js.get(&state, "hooks")?;
    if !js.is_undefined(&js.get(&options, "models")?) {
        return js.get(&options, "models");
    }
    let facts = || {
        let existing = js.get(&state, "catalog")?;
        let cache = if js.is_undefined(&existing) {
            existing
        } else {
            js.record(&[
                ("key", js.get(&existing, "key")?),
                ("expiresAt", js.get(&existing, "expiresAt")?),
            ])?
        };
        let input = js.record(&[
            ("projectId", js.get(file, "projectId")?),
            ("refreshToken", js.get(&js.get(file, "tokens")?, "refresh_token")?),
            ("now", js.call(&js.global_value("Date")?, "now", &[])?),
            ("cache", cache),
        ])?;
        policy(js, &hooks, "antigravity.cache", [input, js.undefined()])
    };
    let cached = js.get(&state, "catalog")?;
    if !js.is_undefined(&cached) && js.truthy(&js.get(&facts()?, "valid")?) {
        return js.get(&cached, "models");
    }
    let origin = js.get(&js.new_instance("URL", &[js.get(&state, "base")?])?, "origin")?;
    let data = js.array(&[state.clone(), file.clone(), signal])?;
    let discover = callback_with(js, &data, discover_catalog)?;
    let models = scope
        .wait_result(js.call(
            &hooks,
            "observeModelCatalogOperation",
            &[
                js.get(receiver, "context")?,
                js.get(receiver, "provider")?,
                origin,
                discover,
            ],
        ))
        .await?;
    let policy = facts()?;
    js.set(
        &state,
        "catalog",
        &js.record(&[
            ("key", js.get(&policy, "key")?),
            ("models", models.clone()),
            ("expiresAt", js.get(&policy, "expiresAt")?),
        ])?,
    )?;
    Ok(models)
}

fn discover_catalog<J: Js>(js: J, data: J::Value, _: &[J::Value]) -> JsResult<J> {
    let state = js.get(&data, "0")?;
    let file = js.get(&data, "1")?;
    let input = js.record(&[
        ("projectId", js.get(&file, "projectId")?),
        ("accessToken", js.get(&js.get(&file, "tokens")?, "access_token")?),
    ])?;
    let config = js.object()?;
    js.spread(&config, js.get(&state, "options")?)?;
    js.set(&config, "signal", &js.get(&data, "2")?)?;
    js.call(
        &js.get(&state, "hooks")?,
        "task",
        &[js.string("catalog"), input, config],
    )
}

fn build_body<J: Js>(js: J, hooks: &J::Value, request: &J::Value) -> JsResult<J> {
    let body = default(js, js.get(request, "providerOptionsBody")?, || js.object())?;
    policy(js, hooks, "antigravity.body", [body.clone(), js.undefined()])?;
    let connection = js.get(request, "connection")?;
    let project = js.get(&connection, "projectId")?;
    let session = js.get(&connection, "sessionId")?;
    let model = js.get(&js.get(request, "options")?, "model")?;
    let wire = js.call(hooks, "serializeAntigravityRequest", from_ref(request))?;
    let body = js.call(hooks, "mergeRequestBody", &[wire, body])?;
    let input = js.record(&[
        ("projectId", project),
        ("sessionId", session),
        ("model", model),
        ("body", body),
    ])?;
    let uuid = js.function(move |_| js.call(&js.global_value("crypto")?, "randomUUID", &[]))?;
    policy(
        js,
        hooks,
        "antigravity.envelope",
        [input, js.record(&[("uuid", uuid)])?],
    )
}
