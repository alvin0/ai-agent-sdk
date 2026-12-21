mod headers;

use super::{
    configuration::auth,
    values::{freeze, is_array, js_value, policy},
};
use crate::js_glue::{Js, JsResult, promise::promise};
use serde_json::{Value, json};
use std::{cell::RefCell, rc::Rc, slice::from_ref};

// Per-connect state never escapes to a host callback. A multi-scheme driver
// borrows it through weak continuations for the duration of its task.
struct Connection<V> {
    hooks: V,
    options: V,
    host: V,
    provider: V,
    signal: V,
    context: V,
    base: V,
    layers: V,
    output: RefCell<Option<Output<V>>>,
    models: RefCell<Option<V>>,
}

// Discovery borrows only the completed dictionary. All other connection
// fields stay private until discovery and auth have both settled.
struct Output<V> {
    headers: V,
    sensitive: V,
    query: Option<(V, V)>,
    bounds: Vec<(&'static str, V)>,
    fetch: Option<V>,
    retry: V,
}

impl<V> Output<V> {
    fn publish<J: Js<Value = V>>(self, js: J, base: V, models: V) -> JsResult<J> {
        let mut fields = vec![
            ("baseUrl", base),
            ("headers", self.headers),
            ("sensitiveHeaderNames", self.sensitive),
        ];
        if let Some((query, names)) = self.query {
            fields.extend([("queryOverrides", query), ("sensitiveQueryParamNames", names)]);
        }
        let (limits, defaults): (Vec<_>, Vec<_>) = self
            .bounds
            .into_iter()
            .partition(|(key, _)| !matches!(*key, "defaultMaxTokens" | "defaultContextWindow"));
        let mut fetch = self.fetch;
        for (key, value) in limits {
            if key == "requestLoggerTimeoutMs"
                && let Some(method) = fetch.take()
            {
                fields.push(("fetch", method));
            }
            fields.push((key, value));
        }
        if let Some(method) = fetch {
            fields.push(("fetch", method));
        }
        fields.extend([("retryPolicy", self.retry), ("models", models)]);
        fields.extend(defaults);
        js.record_static(&fields)
    }
}

pub(super) fn connect<J: Js>(js: J, [host, provider, input]: [J::Value; 3], hooks: J::Value) -> JsResult<J> {
    promise(js, move |scope| async move {
        let state = prepare(js, host, provider, (input, hooks))?;
        let host = state.host.clone();
        let provider = state.provider.clone();
        let context = state.context.clone();
        let bounded = state.signal.clone();
        let hooks = state.hooks.clone();
        let schemes = js.get_static(&state.options, "auth")?;
        let array = is_array(js, &schemes)?;
        let state = Rc::new(state);
        if array && js.numeric(&js.get_static(&schemes, "length")?) != Some(1.0) {
            let auth = auth::effects(js, hooks.clone(), [host, provider, bounded.clone(), context], schemes)?;
            let count = js.get_static(&auth, "count")?;
            let effects = effects(js, &state, &auth)?;
            let control = js.record_static(&[("signal", bounded)])?;
            let fields = js.record_static(&[("count", count)])?;
            let pending = js.call_static(
                &hooks,
                "run",
                &[js.string("configuredConnection"), effects, control, fields],
            )?;
            scope.wait_result(Ok(pending)).await?;
        } else {
            let input = js.record_static(&[("signal", bounded.clone()), ("context", context)])?;
            let scheme = if array { js.get_static(&schemes, "0")? } else { schemes };
            let pending = auth::scheme(js, hooks.clone(), [host, scheme, provider, input])?;
            let resolved = scope.wait_result(single_scheme(js, &pending, bounded)).await?;
            let auth = headers::single(js, &hooks, &resolved)?;
            if !apply_auth(js, &state, auth)? {
                let models = scope.wait_result(discover(js, &state)).await?;
                state.models.replace(Some(models));
            }
        }
        let fields = state
            .output
            .take()
            .ok_or_else(|| js.error("TypeError", "Missing configured connection"))?;
        let models = state.models.take().unwrap_or_else(|| js.undefined());
        let output = fields.publish(js, state.base.clone(), models)?;
        super::transport_config::connection(
            js,
            "connectionMark",
            [output, js.undefined(), js.undefined()],
            &js.get_static(&hooks, "transportHooks")?,
        )
    })
}

fn prepare<J: Js>(
    js: J,
    host: J::Value,
    provider: J::Value,
    (input, hooks): (J::Value, J::Value),
) -> JsResult<J, Connection<J::Value>> {
    let signal = js.get_static(&input, "signal")?;
    let context = js.get_static(&input, "context")?;
    let model = js.get_static(&input, "model")?;
    let options = js.get_static(&host, "options")?;
    let config = configuration(js, &hooks, &options)?;
    let bounded = deadline(js, &hooks, (&config, &options), signal)?;
    let base = base_url(js, &config, &options, &hooks)?;
    let layers = headers::resolve(
        js,
        headers::Sources {
            hooks: &hooks,
            options: &options,
            config: &config,
            host: &host,
            provider: &provider,
            signal: &bounded,
            context: &context,
            model: &model,
        },
    )?;
    Ok(Connection {
        hooks,
        options,
        host,
        provider,
        signal: bounded,
        context,
        base,
        layers,
        output: RefCell::default(),
        models: RefCell::default(),
    })
}
fn base_url<J: Js>(js: J, config: &J::Value, options: &J::Value, hooks: &J::Value) -> JsResult<J> {
    cache(js, config, "baseUrl", || {
        let value = super::values::json_value(js, js.get_static(options, "baseUrl")?)?;
        js_value(
            js,
            &policy((js, hooks), "normalizeBase", &json!([value]), |_, _| Ok(Value::Null))?,
        )
    })
}

fn single_scheme<J: Js>(js: J, pending: &J::Value, bounded: J::Value) -> JsResult<J> {
    crate::js_glue::promise::race_abort_discard(
        js,
        pending,
        bounded,
        (
            "HTTP provider operation aborted",
            js.entry("discardAuth", |js, _| Ok(js.undefined()))?,
        ),
    )
}

fn configuration<J: Js>(js: J, hooks: &J::Value, options: &J::Value) -> JsResult<J> {
    let mut configs = js.get_static(hooks, "configurations")?;
    if js.is_undefined(&configs) {
        configs = js.new_instance("WeakMap", &[])?;
        js.set_static(hooks, "configurations", &configs)?;
    }
    let mut config = js.call_static(&configs, "get", from_ref(options))?;
    if js.nullish(&config) {
        config = js.object()?;
        js.call_static(&configs, "set", &[options.clone(), config.clone()])?;
    }
    Ok(config)
}

fn deadline<J: Js>(
    js: J,
    hooks: &J::Value,
    (config, options): (&J::Value, &J::Value),
    signal: J::Value,
) -> JsResult<J> {
    let timeout = cache(js, config, "timeoutMs", || {
        let value = js.get_static(options, "requestTimeoutMs")?;
        let value = if js.nullish(&value) {
            js.get_static(hooks, "DEFAULT_REQUEST_TIMEOUT_MS")?
        } else {
            value
        };
        policy(
            (js, hooks),
            "positiveFinite",
            &json!([js.numeric(&value), "requestTimeoutMs"]),
            |_, _| Ok(Value::Null),
        )?;
        Ok(value)
    })?;
    let timeout = js.call(&js.global_value("AbortSignal")?, "timeout", &[timeout])?;
    if js.is_undefined(&signal) {
        Ok(timeout)
    } else {
        js.combine_abort_signals(&[signal, timeout])
    }
}

fn discover<J: Js>(js: J, state: &Connection<J::Value>) -> JsResult<J> {
    let host = state.host.clone();
    let catalog = js.get_static(&host, "catalogCache")?;
    let invocation = js.record_static(&[("signal", state.signal.clone()), ("context", state.context.clone())])?;
    let headers = state
        .output
        .borrow()
        .as_ref()
        .map(|fields| fields.headers.clone())
        .ok_or_else(|| js.error("TypeError", "Missing configured connection"))?;
    let args = [state.provider.clone(), state.base.clone(), headers, invocation];
    let hooks = js.get_static(&host, "catalogHooks")?;
    if js.is_undefined(&hooks) {
        js.call_static(&catalog, "resolve", &args)
    } else {
        super::catalog::dispatch(js, "catalogResolve", [catalog, js.array(&args)?, js.undefined()], hooks)
    }
}

fn effects<J: Js>(js: J, state: &Rc<Connection<J::Value>>, auth: &J::Value) -> JsResult<J> {
    let weak = Rc::downgrade(state);
    let merge = js.function(move |[auth, resolved, _]| {
        let state = weak
            .upgrade()
            .ok_or_else(|| js.error("TypeError", "Expired connection"))?;
        let auth = js.call(&auth, "collect", &[resolved])?;
        let rows = headers::capture(js, &state.hooks, &js.get_static(&auth, "headers")?)?;
        apply_auth(js, &state, (rows, js.get_static(&auth, "query")?)).map(|done| js.boolean(done))
    })?;
    let merge = js.call_static(&merge, "bind", &[js.undefined(), auth.clone()])?;
    let weak = Rc::downgrade(state);
    let models = js.function(move |_| {
        let state = weak
            .upgrade()
            .ok_or_else(|| js.error("TypeError", "Expired connection"))?;
        promise(js, move |scope| async move {
            let result = discover(js, &state)?;
            let models = scope.wait_result(Ok(result)).await?;
            state.models.replace(Some(models));
            Ok(js.undefined())
        })
    })?;
    js.record_static(&[
        ("scheme", js.get_static(auth, "scheme")?),
        ("mergeAuth", merge),
        ("models", models),
    ])
}

fn apply_auth<J: Js>(
    js: J,
    state: &Connection<J::Value>,
    (rows, query): (headers::Layer<J::Value>, J::Value),
) -> JsResult<J, bool> {
    let hooks = state.hooks.clone();
    let (headers, sensitive) = headers::authorized(js, &hooks, rows, &state.layers)?;
    let query = if js.is_undefined(&query) {
        None
    } else {
        let names = js.call(&js.global_value("Object")?, "keys", from_ref(&query))?;
        if js.truthy(&js.get_static(&names, "length")?) {
            Some((query, freeze(js, names)?))
        } else {
            None
        }
    };
    let options = state.options.clone();
    let bounds = connection_options(js, &options, &hooks)?;
    let fetch = if js.is_undefined(&js.get_static(&options, "fetch")?) {
        None
    } else {
        Some(js.get_static(&options, "fetch")?)
    };
    let retry = js.get_static(&state.host, "retry")?;
    state.output.replace(Some(Output {
        headers,
        sensitive,
        query,
        bounds,
        fetch,
        retry,
    }));
    let models = js.get_static(&options, "models")?;
    let present = !js.is_undefined(&models);
    state.models.replace(Some(models));
    Ok(present)
}

// These values are already captured on the provider. Copy them in policy
// order without serializing handles or allocating an identity map.
type Options<V> = Vec<(&'static str, V)>;
fn connection_options<J: Js>(js: J, source: &J::Value, hooks: &J::Value) -> JsResult<J, Options<J::Value>> {
    use crate::provider_http::policy::CONNECTION_FIELDS;
    let capability = js.get_static(hooks, "plainData")?;
    let keys = CONNECTION_FIELDS.map(|(key, _)| key);
    let batch = if js.is_undefined(&capability) {
        js.undefined()
    } else {
        let plain = js.invoke(&capability, hooks, &[])?;
        js.get_static(&plain, "hostBatch")?
    };
    let values = if js.is_undefined(&batch) {
        keys.iter()
            .map(|key| js.get_static(source, key))
            .collect::<JsResult<J, Vec<_>>>()?
    } else {
        crate::js_glue::host_batch::read(js, &batch, source, (keys, false))?.values(js)?
    };
    let mut fields = Vec::with_capacity(keys.len());
    for ((field, default), mut value) in CONNECTION_FIELDS.into_iter().zip(values) {
        if js.nullish(&value)
            && let Some(n) = default
        {
            value = js.number(f64::from(n));
        }
        if !js.is_undefined(&value) {
            fields.push((field, value));
        }
    }
    Ok(fields)
}

fn cache<J: Js>(js: J, config: &J::Value, key: &str, read: impl FnOnce() -> JsResult<J>) -> JsResult<J> {
    let value = js.get(config, key)?;
    if !js.nullish(&value) {
        return Ok(value);
    }
    let value = read()?;
    js.set(config, key, &value)?;
    Ok(value)
}
