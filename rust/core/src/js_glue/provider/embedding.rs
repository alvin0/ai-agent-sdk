mod gemini;
mod openai;
mod request;

use super::values::freeze;
use crate::js_glue::{Js, JsResult, callback::callback_with, promise::promise};
use std::slice::from_ref;

pub(super) fn dispatch<J: Js>(js: J, method: &str, [instance, args, _]: [J::Value; 3], hooks: J::Value) -> JsResult<J> {
    let arg = |key| js.get(&args, key);
    let openai = js.equal(&js.get(&hooks, "displayName")?, &js.string("OpenAI"));
    match method {
        "embeddingCatalog" => return gemini::catalog(js, &hooks),
        "embeddingPlugin" if openai => return openai::plugin(js, &hooks, arg("0")?),
        "embeddingPlugin" => return gemini::plugin(js, &hooks, arg("0")?),
        _ => {}
    }
    let mut registry = js.get(&hooks, "instances")?;
    if method == "embeddingInit" {
        if js.is_undefined(&registry) {
            registry = js.new_instance("WeakMap", &[])?;
            js.set(&hooks, "instances", &registry)?;
        }
        let options = arg("0")?;
        let state = if openai {
            openai::capture(js, &hooks, options)?
        } else {
            gemini::capture(js, &hooks, options)?
        };
        return js.call(&registry, "set", &[instance, state]);
    }
    if method == "embeddingProviderInfo" {
        return js.record(&[("id", arg("0")?), ("name", js.get(&hooks, "displayName")?)]);
    }
    if method == "embeddingProfile" {
        return if openai {
            openai::profile(js, &hooks, arg("0")?, arg("1")?)
        } else {
            gemini::profile(js, &hooks, arg("0")?, arg("1")?)
        };
    }
    let state = js.call(&registry, "get", from_ref(&instance))?;
    if js.is_undefined(&state) {
        return Err(js.error("TypeError", "Invalid embedding adapter receiver"));
    }
    let adapter = Adapter {
        js,
        hooks,
        state,
        openai,
    };
    if openai && matches!(method, "embeddingList" | "embeddingResolve") {
        js.opt_call(
            &arg(if method == "embeddingList" { "1" } else { "2" })?,
            "throwIfAborted",
            &[],
        )?;
    }
    match method {
        "embeddingRetry" => js.get(&adapter.state, "retryPolicy"),
        "embeddingList" => adapter.list(arg("0")?),
        "embeddingResolve" => {
            let model = adapter.resolve(arg("0")?, arg("1")?)?;
            js.call(&js.global_value("Promise")?, "resolve", &[model])
        }
        "embeddingPrepare" => adapter.prepare(instance, [arg("0")?, arg("1")?, arg("2")?], [arg("3")?, arg("4")?]),
        "embeddingBatch" => adapter.batch(instance, arg("0")?, arg("1")?),
        _ => Err(js.error("TypeError", "Unknown embedding adapter operation")),
    }
}

struct Adapter<J: Js> {
    js: J,
    hooks: J::Value,
    state: J::Value,
    openai: bool,
}

struct Attempt<J: Js> {
    connection: J::Value,
    model: J::Value,
    profile: J::Value,
    batch: J::Value,
    context: J::Value,
}

impl<J: Js> Adapter<J> {
    fn resolve(&self, provider: J::Value, model: J::Value) -> JsResult<J> {
        let js = self.js;
        js.call(
            &self.hooks,
            "resolvedEmbeddingCatalogModelInfo",
            &[provider, model, js.get(&self.state, "models")?],
        )
    }

    fn list(&self, provider: J::Value) -> JsResult<J> {
        let js = self.js;
        let models = js.get(&self.state, "models")?;
        let results = js
            .elements(&models)?
            .into_iter()
            .map(|model| js.call(&self.hooks, "embeddingCatalogModelInfo", &[provider.clone(), model]))
            .collect::<JsResult<J, Vec<_>>>()?;
        js.call(
            &js.global_value("Promise")?,
            "resolve",
            &[freeze(js, js.array(&results)?)?],
        )
    }

    fn prepare(
        self,
        instance: J::Value,
        [provider, model, options]: [J::Value; 3],
        [signal, context]: [J::Value; 2],
    ) -> JsResult<J> {
        let js = self.js;
        promise(js, move |scope| async move {
            if self.openai {
                let connection = openai::connect(&self, &scope, [provider.clone(), signal, context.clone()]).await?;
                scope.checkpoint().await?;
                let model = self.resolve(provider, model)?;
                let profile = js.call(&instance, "embeddingProfile", &[model.clone(), options.clone()])?;
                return self.prepared([connection, model, profile], options, context);
            }
            let model = scope
                .wait_result(Ok(js.call(
                    &instance,
                    "resolveEmbeddingModel",
                    &[provider.clone(), model, signal.clone()],
                )?))
                .await?;
            let profile = js.call(&instance, "embeddingProfile", &[model.clone(), options.clone()])?;
            let connection = gemini::connect(&self, &scope, [provider, signal, context.clone()]).await?;
            self.prepared([connection, model, profile], options, context)
        })
    }

    fn prepared(
        &self,
        [connection, model, profile]: [J::Value; 3],
        options: J::Value,
        context: J::Value,
    ) -> JsResult<J> {
        let js = self.js;
        let space = js.call(&self.hooks, "deriveSpaceId", from_ref(&profile))?;
        let limits = js.call(
            &self.hooks,
            "resolveBatchLimits",
            &[model.clone(), js.get(&options, "limits")?],
        )?;
        let state = js.record(&[
            ("hooks", self.hooks.clone()),
            ("connection", connection),
            ("model", model.clone()),
            ("profile", profile.clone()),
            ("context", context),
            ("openai", js.boolean(self.openai)),
        ])?;
        let embed = callback_with(js, &state, |js, state, args| {
            let first = |index| args.get(index).cloned().unwrap_or_else(|| js.undefined());
            let batch = first(0);
            let mut context = first(1);
            if js.is_undefined(&context) {
                context = js.get(&state, "context")?;
            }
            promise(js, move |scope| send_prepared(js, scope, state, [batch, context]))
        })?;
        freeze(
            js,
            js.record(&[
                ("model", model),
                ("profile", profile),
                ("spaceId", space),
                ("limits", limits),
                ("embedBatch", embed),
            ])?,
        )
    }

    fn batch(self, instance: J::Value, batch: J::Value, context: J::Value) -> JsResult<J> {
        let js = self.js;
        promise(js, move |scope| async move {
            if self.openai {
                let connection = openai::connect(
                    &self,
                    &scope,
                    [js.get(&batch, "provider")?, js.get(&batch, "signal")?, context.clone()],
                )
                .await?;
                scope.checkpoint().await?;
                let model = self.resolve(js.get(&batch, "provider")?, js.get(&batch, "model")?)?;
                let attempt = Attempt {
                    connection,
                    model,
                    profile: js.undefined(),
                    batch,
                    context,
                };
                return openai::send(js, &scope, &self.hooks, attempt).await;
            }
            let model = scope
                .wait_result(Ok(js.call(
                    &instance,
                    "resolveEmbeddingModel",
                    &[
                        js.get(&batch, "provider")?,
                        js.get(&batch, "model")?,
                        js.get(&batch, "signal")?,
                    ],
                )?))
                .await?;
            let options = js.object()?;
            if !js.is_undefined(&js.get(&batch, "dimensions")?) {
                js.set(&options, "dimensions", &js.get(&batch, "dimensions")?)?;
            }
            let profile = js.call(&instance, "embeddingProfile", &[model.clone(), options])?;
            let connection = gemini::connect(
                &self,
                &scope,
                [js.get(&batch, "provider")?, js.get(&batch, "signal")?, context.clone()],
            )
            .await?;
            gemini::send(
                js,
                &scope,
                &self.hooks,
                Attempt {
                    connection,
                    model,
                    profile,
                    batch,
                    context,
                },
            )
            .await
        })
    }
}

async fn send_prepared<J: Js>(
    js: J,
    scope: crate::js_glue::promise::Scope<J>,
    state: J::Value,
    [batch, context]: [J::Value; 2],
) -> JsResult<J> {
    let hooks = js.get(&state, "hooks")?;
    let attempt = Attempt {
        connection: js.get(&state, "connection")?,
        model: js.get(&state, "model")?,
        profile: js.get(&state, "profile")?,
        batch,
        context,
    };
    if js.truthy(&js.get(&state, "openai")?) {
        openai::send(js, &scope, &hooks, attempt).await
    } else {
        gemini::send(js, &scope, &hooks, attempt).await
    }
}

fn plugin_setup<J: Js>(js: J, adapter: &J::Value) -> JsResult<J> {
    callback_with(js, adapter, |js, adapter, args| {
        let registrar = args.first().cloned().unwrap_or_else(|| js.undefined());
        let remove = js.call(&registrar, "registerEmbeddingAdapter", &[adapter])?;
        callback_with(js, &remove, |js, remove, _| {
            js.invoke(&remove, &js.undefined(), &[])?;
            Ok(js.undefined())
        })
    })
}

fn optional<J: Js>(js: J, target: &J::Value, key: &str, value: J::Value) -> JsResult<J, ()> {
    if !js.is_undefined(&value) {
        js.set(target, key, &value)?;
    }
    Ok(())
}

fn null_logger<J: Js>(js: J, hooks: &J::Value) -> JsResult<J> {
    let logger = js.get(hooks, "nullLogger")?;
    if !js.is_undefined(&logger) {
        return Ok(logger);
    }
    let logger = js.object()?;
    let child = callback_with(js, &logger, |_, logger, _| Ok(logger))?;
    js.set(&logger, "child", &child)?;
    for name in ["trace", "debug", "info", "warn", "error", "fatal"] {
        js.set(&logger, name, &js.function(move |_| Ok(js.undefined()))?)?;
    }
    let logger = freeze(js, logger)?;
    js.set(hooks, "nullLogger", &logger)?;
    Ok(logger)
}
