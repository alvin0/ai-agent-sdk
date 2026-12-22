use super::{Js, JsResult, callback, leaf_effect as effect, promise};

pub(super) fn dispatch<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let mode = js.text(&js.get(args, "0")?).unwrap_or_default();
    let adapter = js.get(args, "1")?;
    let provider = js.get(args, "2")?;
    match mode.as_str() {
        "provider" => js.record(&[("id", provider.clone()), ("name", provider)]),
        "list" => resolve(js, js.array(&[])?),
        "model" => {
            let model = js.get(args, "3")?;
            resolve(
                js,
                js.record(&[("provider", provider), ("id", model.clone()), ("name", model)])?,
            )
        }
        "embeddingModel" => {
            let model = js.get(args, "3")?;
            let unknown = js.get(args, "4")?;
            resolve(js, js.invoke(&unknown, &js.undefined(), &[provider, model])?)
        }
        "catalog" => {
            let options = js.get(args, "3")?;
            promise::promise(js, |scope| async move {
                catalog(js, &scope, &adapter, (provider, &options)).await
            })
        }
        "prepare" | "prepareEmbedding" => {
            let args = args.clone();
            promise::promise(js, |scope| async move {
                prepare(js, &scope, (&mode, &args), (&adapter, provider)).await
            })
        }
        _ => Err(js.error("TypeError", "Unknown adapter default operation")),
    }
}

fn resolve<J: Js>(js: J, value: J::Value) -> JsResult<J> {
    js.call_static(&js.global_value("Promise")?, "resolve", &[value])
}

async fn catalog<J: Js>(
    js: J,
    scope: &promise::Scope<J>,
    adapter: &J::Value,
    (provider, options): (J::Value, &J::Value),
) -> JsResult<J> {
    let models = callback::call_value(js, scope, "listModels", || {
        js.call_static(
            adapter,
            "listModels",
            &[provider.clone(), js.get_static(options, "signal")?],
        )
    })
    .await?;
    let date = js.new_instance("Date", &[])?;
    let timestamp = js.call_static(&date, "toISOString", &[])?;
    let info = js.object()?;
    js.spread(&info, js.call_static(adapter, "providerInfo", &[provider])?)?;
    let info = effect::freeze(js, info)?;
    let state = if js.numeric(&js.get_static(&models, "length")?) == Some(0.0) {
        "empty"
    } else {
        "fresh"
    };
    let items = js.call_static(&js.global_value("Array")?, "from", &[models])?;
    let items = effect::freeze(js, items)?;
    effect::freeze(
        js,
        js.record(&[
            ("provider", info),
            ("state", js.string(state)),
            ("revision", js.string("adapter-uncached")),
            ("models", items),
            ("observedAt", timestamp),
        ])?,
    )
}

async fn prepare<J: Js>(
    js: J,
    scope: &promise::Scope<J>,
    (kind, args): (&str, &J::Value),
    (adapter, provider): (&J::Value, J::Value),
) -> JsResult<J> {
    let embedding = kind == "prepareEmbedding";
    let model = js.get(args, "3")?;
    let signal = js.get(args, "4")?;
    let context = js.get(args, "5")?;
    let resolve = if embedding {
        "resolveEmbeddingModel"
    } else {
        "resolveModel"
    };
    let model = callback::call_value(js, scope, resolve, || {
        js.call_static(adapter, resolve, &[provider, model, signal])
    })
    .await?;
    let result = js.record(&[("model", model.clone())])?;
    if embedding {
        let options = js.get(args, "6")?;
        let hooks = js.get(args, "7")?;
        let profile = js.call_static(adapter, "embeddingProfile", &[model.clone(), options.clone()])?;
        js.define(&result, "profile", &profile)?;
        let space = js.call_static(&hooks, "deriveSpaceId", &[profile])?;
        js.define(&result, "spaceId", &space)?;
        let limits = js.call_static(
            &hooks,
            "resolveBatchLimits",
            &[model, js.get_static(&options, "limits")?],
        )?;
        js.define(&result, "limits", &limits)?;
    }
    let state = js.record(&[("adapter", adapter.clone()), ("context", context)])?;
    let method = if embedding { "embedBatch" } else { "stream" };
    let dispatch = callback::bind_callback(js, &state, move |[state, input, invocation]| {
        let adapter = js.get_static(&state, "adapter")?;
        let context = if js.is_undefined(&invocation) {
            js.get_static(&state, "context")?
        } else {
            invocation
        };
        js.call_static(&adapter, method, &[input, context])
    })?;
    js.define(&result, method, &dispatch)?;
    if embedding {
        effect::freeze(js, result)
    } else {
        Ok(result)
    }
}
