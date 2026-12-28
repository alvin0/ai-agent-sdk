//! Provider activation: every captured provider installs through a
//! `ProviderActivationHost`, which records its routes, middleware and
//! generation so a failed startup can roll each one back.

use super::{Js, JsResult};

pub(super) fn dispatch<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let operation = js.text(&js.get_static(args, "0")?).unwrap_or_default();
    let input = js.elements(&js.get_static(args, "1")?)?;
    let hooks = js.get_static(args, "2")?;
    let at = |index: usize| input.get(index).cloned().unwrap_or_else(|| js.undefined());
    match operation.as_str() {
        "generation" => activate(js, &hooks, [at(0), at(1), at(2), at(3)], false),
        "embedding" => activate(js, &hooks, [at(0), at(1), at(2), at(3)], true),
        "runtime" => runtime(js, &hooks, &at(0)),
        _ => Err(js.error("TypeError", "Unknown provider activation operation")),
    }
}

fn freeze<J: Js>(js: J, value: J::Value) -> JsResult<J> {
    js.call(&js.global_value("Object")?, "freeze", &[value])
}

/// Install each provider in order; returns the registrations installed.
fn activate<J: Js>(
    js: J,
    hooks: &J::Value,
    [registry, providers, logger, options]: [J::Value; 4],
    embedding: bool,
) -> JsResult<J> {
    let options = if js.is_undefined(&options) {
        js.object()?
    } else {
        options
    };
    let context = js.record(&[
        ("hooks", hooks.clone()),
        ("registry", registry),
        ("logger", logger),
        ("options", options.clone()),
        ("embedding", js.boolean(embedding)),
    ])?;
    let (start, _scope) = js.scoped_function(move |[provider, installed, index]| {
        start(js, &context, [provider, installed, index])?;
        Ok(js.undefined())
    })?;
    js.call(hooks, "installProviders", &[providers, options, start])
}

fn start<J: Js>(js: J, context: &J::Value, [provider, installed, index]: [J::Value; 3]) -> JsResult<J> {
    let embedding = js.get_static(context, "embedding")?;
    let input = js.record(&[
        ("provider", provider.clone()),
        ("logger", js.get_static(context, "logger")?),
        ("options", js.get_static(context, "options")?),
        ("installed", installed),
        ("index", index),
        ("embedding", embedding.clone()),
    ])?;
    let hooks = js.get_static(context, "hooks")?;
    let host = js.construct(&js.get_static(&hooks, "ProviderActivationHost")?, &[input])?;
    let unit = Unit {
        js,
        context: context.clone(),
        provider,
        host: host.clone(),
    };
    let install = if js.truthy(&embedding) {
        js.function(move |_| unit.install_embedding())?
    } else {
        js.function(move |_| unit.install_generation())?
    };
    js.call(&host, "install", &[install])
}

/// One provider being installed, with the host that records it.
#[derive(Clone)]
struct Unit<J: Js> {
    js: J,
    context: J::Value,
    provider: J::Value,
    host: J::Value,
}

impl<J: Js> Unit<J> {
    fn install_generation(&self) -> JsResult<J> {
        let js = self.js;
        let unit = self.clone();
        let setup = js.function(move |[upstream, _, _]| unit.setup_generation(upstream))?;
        let entry = js.record(&[
            ("id", js.get_static(&self.provider, "id")?),
            ("displayName", js.get_static(&self.provider, "displayName")?),
            ("family", js.get_static(&self.provider, "family")?),
            ("setup", setup),
        ])?;
        js.call(&js.get_static(&self.context, "registry")?, "install", &[entry])
    }

    fn setup_generation(&self, upstream: J::Value) -> JsResult<J> {
        let js = self.js;
        let register = {
            let (host, upstream) = (self.host.clone(), upstream.clone());
            js.function(move |[routes, adapter, _]| {
                let forward = adapter_forward(js, upstream.clone(), adapter)?;
                js.call(&host, "registerRoutes", &[routes, forward])
            })?
        };
        let middleware = {
            let host = self.host.clone();
            js.function(move |[middleware, _, _]| {
                let upstream = upstream.clone();
                let forward = js.function(move |_| js.call(&upstream, "use", std::slice::from_ref(&middleware)))?;
                js.call(&host, "use", &[forward])
            })?
        };
        let registrar = js.record(&[
            ("logger", js.get_static(&self.context, "logger")?),
            ("registerAdapter", register),
            ("use", middleware),
        ])?;
        self.setup(freeze(js, registrar)?)?;
        super::callback::bind_callback(js, &self.host, move |[host, _, _]| {
            js.call(&host, "closeGeneration", &[])
        })
    }

    fn install_embedding(&self) -> JsResult<J> {
        let js = self.js;
        let register = {
            let (host, registry) = (self.host.clone(), js.get_static(&self.context, "registry")?);
            js.function5(move |[routes, adapter, models, _, _]| {
                let forward = embedding_forward(js, registry.clone(), adapter, models)?;
                js.call(&host, "registerRoutes", &[routes, forward])
            })?
        };
        let registrar = js.record(&[
            ("logger", js.get_static(&self.context, "logger")?),
            ("registerEmbeddingAdapter", register),
        ])?;
        self.setup(freeze(js, registrar)?)?;
        Ok(js.undefined())
    }

    /// Run the provider's own setup with its registrar, under the host.
    fn setup(&self, registrar: J::Value) -> JsResult<J> {
        let js = self.js;
        let provider = self.provider.clone();
        let run = js.function(move |_| js.call(&provider, "setup", std::slice::from_ref(&registrar)))?;
        js.call(&self.host, "setup", &[run])
    }
}

/// Generation providers, then embedding providers, in the order the policy
/// names; the frozen list of every registration either installed.
fn runtime<J: Js>(js: J, hooks: &J::Value, input: &J::Value) -> JsResult<J> {
    let installed = js.array(&[])?;
    let shared = js.record(&[("installed", installed.clone())])?;
    let options = js.record(&[
        ("signal", js.get_static(input, "signal")?),
        ("deadlines", js.get_static(input, "deadlines")?),
        ("shared", shared),
    ])?;
    let (hooks_for, input_for) = (hooks.clone(), input.clone());
    // Both installation loops finish before the registrations are returned.
    let (step, _scope) = js.scoped_function(move |[kind, _, _]| {
        let field = |key: &'static str| js.get_static(&input_for, key);
        if js.text(&kind).as_deref() == Some("generation") {
            let args = [
                field("registry")?,
                field("providers")?,
                field("logger")?,
                options.clone(),
            ];
            activate(js, &hooks_for, args, false)?;
        } else {
            let args = [
                field("embeddingRegistry")?,
                field("embeddingProviders")?,
                field("logger")?,
                options.clone(),
            ];
            activate(js, &hooks_for, args, true)?;
        }
        Ok(js.null())
    })?;
    js.call(
        hooks,
        "compositionPolicy",
        &[js.string("embeddingActivateProviders"), js.null(), step],
    )?;
    let copy = js.call_static(&installed, "slice", &[])?;
    freeze(js, copy)
}

/// Register a captured route's adapter with the upstream registrar.
fn adapter_forward<J: Js>(js: J, upstream: J::Value, adapter: J::Value) -> JsResult<J> {
    js.function(move |[captured, _, _]| js.call(&upstream, "registerAdapter", &[captured, adapter.clone()]))
}

/// Register a captured route's embedding adapter with the embedding registry.
fn embedding_forward<J: Js>(js: J, registry: J::Value, adapter: J::Value, models: J::Value) -> JsResult<J> {
    js.function(move |[captured, _, _]| {
        js.call(
            &registry,
            "registerEmbeddingAdapter",
            &[captured, adapter.clone(), models.clone()],
        )
    })
}
