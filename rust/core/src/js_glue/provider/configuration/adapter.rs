pub(in crate::js_glue::provider) mod owned;
mod request;

use super::super::values::freeze;
use crate::js_glue::{Js, JsResult, Type, promise::promise};

pub(in crate::js_glue::provider) fn adapter<J: Js>(
    js: J,
    action: &str,
    [receiver, arguments, _]: [J::Value; 3],
    hooks: &J::Value,
) -> JsResult<J> {
    let args = js.elements(&arguments)?;
    if action == "configuredInit" {
        return initialize(js, &receiver, &arg(js, &args, 0), hooks);
    }
    run(js, action, (receiver, &args), hooks)
}

// Scoped to a prepared generation. Only the frozen SDK method table and
// the results of configuredInit live here. Look up the actual receiver
// method on every invocation so replacing it still takes effect.
pub(in crate::js_glue::provider) struct Configuration<V> {
    pub(in crate::js_glue::provider) builtin: std::cell::Cell<bool>,
    retry: V,
    catalog: V,
    methods: V,
    hooks: V,
    options: V,
    dialect: V,
}

impl<V> Configuration<V> {
    pub(in crate::js_glue::provider) fn dual<J: Js<Value = V>>(&self, js: J) -> JsResult<J, bool> {
        let protocol = js.get_static(&self.options, "protocol")?;
        Ok(js.text(&js.get_static(&protocol, "id")?).as_deref() == Some("copilot-dual"))
    }
}

pub(in crate::js_glue::provider) type Target<'a, V> = (&'a V, &'a V, &'a std::cell::OnceCell<Configuration<V>>);

pub(in crate::js_glue::provider) fn invoke<J: Js>(
    js: J,
    (receiver, platform, cache): Target<'_, J::Value>,
    (action, method): (&'static str, &J::Value),
    args: &[J::Value],
) -> JsResult<J> {
    let methods = match cache.get() {
        Some(snapshot) => snapshot.methods.clone(),
        None => js.get_static(platform, "configuredMethods")?,
    };
    if js.nullish(&methods) || js.is_undefined(method) || !js.equal(method, &js.get_static(&methods, action)?) {
        if let Some(config) = cache.get() {
            config.builtin.set(false);
        }
        return js.invoke(method, receiver, args);
    }
    let config = if let Some(cached) = cache.get() {
        cached
    } else {
        let hooks = js.get_static(&methods, "hooks")?;
        let state = owned::state(js, &hooks, receiver)?;
        let snapshot = Configuration {
            builtin: std::cell::Cell::new(js.truthy(&js.get_static(&state, "builtin")?)),
            retry: js.get_object_static(&state, "retry")?,
            catalog: js.get_object_static(&state, "catalog")?,
            methods,
            hooks,
            options: js.get_object_static(&state, "options")?,
            dialect: js.get_object_static(&state, "dialect")?,
        };
        cache.get_or_init(|| snapshot)
    };
    Adapter {
        js,
        hooks: &config.hooks,
        receiver: receiver.clone(),
        options: config.options.clone(),
        dialect: config.dialect.clone(),
        retry: config.retry.clone(),
        catalog: config.catalog.clone(),
    }
    .call(action, args)
}

fn run<J: Js>(js: J, action: &str, (receiver, args): (J::Value, &[J::Value]), hooks: &J::Value) -> JsResult<J> {
    let state = owned::state(js, hooks, &receiver)?;
    let adapter = Adapter {
        js,
        hooks,
        receiver,
        options: js.get_object_static(&state, "options")?,
        dialect: js.get_object_static(&state, "dialect")?,
        retry: if matches!(action, "configuredRetry" | "configuredConnect") {
            js.get_object_static(&state, "retry")?
        } else {
            js.undefined()
        },
        catalog: if matches!(
            action,
            "configuredConnect" | "configuredList" | "configuredModel" | "configuredCatalog"
        ) {
            js.get_object_static(&state, "catalog")?
        } else {
            js.undefined()
        },
    };
    adapter.call(action, args)
}

fn states<J: Js>(js: J, hooks: &J::Value) -> JsResult<J> {
    let mut states = js.get_static(hooks, "states")?;
    if js.is_undefined(&states) {
        states = js.new_instance("WeakMap", &[])?;
        js.set_static(hooks, "states", &states)?;
    }
    Ok(states)
}

fn initialize<J: Js>(js: J, receiver: &J::Value, input: &J::Value, hooks: &J::Value) -> JsResult<J> {
    let options = super::super::copilot_install::configured(js, input, hooks)?;
    owned::publish(js, (receiver, hooks), (input, options), false)
}

struct Adapter<'a, J: Js> {
    js: J,
    hooks: &'a J::Value,
    receiver: J::Value,
    options: J::Value,
    dialect: J::Value,
    retry: J::Value,
    catalog: J::Value,
}

impl<J: Js> Adapter<'_, J> {
    fn call(&self, action: &str, args: &[J::Value]) -> JsResult<J> {
        let js = self.js;
        let first = arg(js, args, 0);
        match action {
            "configuredRetry" => Ok(self.retry.clone()),
            "configuredList" | "configuredModel" | "configuredCatalog" => self.models(action, args, first),
            "configuredDecorate" => self.decorate(first),
            "configuredConnect" => self.connect(args, first),
            "configuredHeaders" => js.object(),
            "configuredRequestLog" => js.opt_call(&self.options, "requestLogger", &[first]),
            "configuredResponseLog" => js.opt_call(&self.options, "responseLogger", &[first]),
            "configuredErrorCode" => {
                let code = js.opt_call(&self.options, "errorCode", args)?;
                if js.nullish(&code) {
                    self.base("providerErrorCode", args)
                } else {
                    Ok(code)
                }
            }
            "configuredClassifier" => self.classifier(),
            "configuredPath" => self.path(&first),
            "configuredBody" => self.body(&first),
            "configuredEncodedBody" => self.encoded_body(&first),
            "configuredCodec" => self.codec(first),
            "configuredTranslate" => js.call(
                &js.get_static(&self.options, "protocol")?,
                "translate",
                &[first, arg(js, args, 1), js.get_static(&self.receiver, "displayName")?],
            ),
            _ => Err(js.error("TypeError", "Unknown configured HTTP adapter method")),
        }
    }

    fn base(&self, name: &str, args: &[J::Value]) -> JsResult<J> {
        let method = self.js.get(&self.js.get_static(self.hooks, "httpPrototype")?, name)?;
        self.js.invoke(&method, &self.receiver, args)
    }

    fn static_catalog(&self) -> JsResult<J, bool> {
        let js = self.js;
        Ok(!js.is_undefined(&js.get_static(&self.options, "models")?)
            || js.is_undefined(&js.get_static(&self.options, "discoverModels")?))
    }

    fn models(&self, action: &str, args: &[J::Value], provider: J::Value) -> JsResult<J> {
        let js = self.js;
        if action == "configuredCatalog" {
            return self.model_catalog(args, provider);
        }
        if !self.static_catalog()? {
            return self.base(
                if action == "configuredList" {
                    "listModels"
                } else {
                    "resolveModel"
                },
                args,
            );
        }
        let value = if action == "configuredList" {
            js.opt_call(&arg(js, args, 1), "throwIfAborted", &[])?;
            self.static_models(&provider)?
        } else {
            js.opt_call(&arg(js, args, 2), "throwIfAborted", &[])?;
            let model = js.call_static(
                self.hooks,
                "resolvedCatalogModelInfo",
                &[
                    provider,
                    arg(js, args, 1),
                    self.model_entries()?,
                    js.get_static(&self.options, "defaultMaxTokens")?,
                    js.get_static(&self.options, "defaultContextWindow")?,
                ],
            )?;
            js.call_static(&self.receiver, "decorateModel", &[model])?
        };
        js.call(&js.global_value("Promise")?, "resolve", &[value])
    }

    fn model_catalog(&self, args: &[J::Value], provider: J::Value) -> JsResult<J> {
        let js = self.js;
        if self.static_catalog()? {
            let value = self.static_snapshot(arg(js, args, 1), provider);
            return promise(js, |_| async move { value });
        }
        let pending = self.base("modelCatalog", args);
        let catalog = self.catalog.clone();
        let dynamic = js.is_undefined(&js.get_static(&self.options, "models")?);
        promise(js, |scope| async move {
            let snapshot = scope.wait_result(pending).await?;
            let failed = if dynamic {
                !js.is_undefined(&js.get_static(&catalog, "failedAt")?)
            } else {
                js.truthy(&js.get_static(&catalog, "failed")?)
            };
            if failed {
                return Err(js.error("Error", "HTTP provider model catalog is unavailable"));
            }
            Ok(snapshot)
        })
    }

    fn static_snapshot(&self, options: J::Value, provider: J::Value) -> JsResult<J> {
        let js = self.js;
        let options = if js.is_undefined(&options) {
            js.object()?
        } else {
            options
        };
        js.opt_call(&js.get_static(&options, "signal")?, "throwIfAborted", &[])?;
        let id = freeze(
            js,
            js.record_static(&[
                ("id", provider.clone()),
                ("name", js.get_static(&self.receiver, "displayName")?),
            ])?,
        )?;
        let models = self.static_models(&provider)?;
        let observed = js.call(&js.new_instance("Date", &[])?, "toISOString", &[])?;
        freeze(
            js,
            js.record_static(&[
                ("provider", id),
                ("state", js.string("static")),
                ("revision", js.string("http-static")),
                ("models", models),
                ("observedAt", observed),
            ])?,
        )
    }

    fn model_entries(&self) -> JsResult<J> {
        let js = self.js;
        let entries = js.get_static(&self.options, "models")?;
        if js.nullish(&entries) {
            js.array(&[])
        } else {
            Ok(entries)
        }
    }

    fn static_models(&self, provider: &J::Value) -> JsResult<J> {
        let js = self.js;
        let hooks = self.hooks.clone();
        let provider = provider.clone();
        let convert = js.function(move |[model, _, _]| {
            freeze(
                js,
                js.call_static(&hooks, "catalogModelInfo", &[provider.clone(), model])?,
            )
        })?;
        freeze(js, js.call_static(&self.model_entries()?, "map", &[convert])?)
    }

    fn decorate(&self, info: J::Value) -> JsResult<J> {
        let value = self
            .js
            .opt_call(&self.options, "describeModel", &[info.clone(), self.dialect.clone()])?;
        Ok(if self.js.nullish(&value) { info } else { value })
    }

    fn connect(&self, args: &[J::Value], provider: J::Value) -> JsResult<J> {
        let js = self.js;
        let host = js.record_static(&[
            ("options", self.options.clone()),
            ("dialect", self.dialect.clone()),
            ("retry", self.retry.clone()),
            ("catalogCache", self.catalog.clone()),
            ("displayName", js.get_static(&self.receiver, "displayName")?),
        ])?;
        let input = js.record_static(&[
            ("signal", arg(js, args, 1)),
            ("context", arg(js, args, 2)),
            ("model", arg(js, args, 3)),
        ])?;
        if js.is_undefined(&js.get_static(&self.options, "models")?) {
            js.set_static(&host, "catalogHooks", &js.get_static(self.hooks, "catalogHooks")?)?;
            let hooks = js.get_static(self.hooks, "connectionHooks")?;
            return super::super::configured_connection::connect(js, [host, provider, input], hooks);
        }
        js.call_static(self.hooks, "configuredConnection", &[host, provider, input])
    }

    fn classifier(&self) -> JsResult<J> {
        let js = self.js;
        let options = self.options.clone();
        let classify = js.get_static(&options, "errorCode")?;
        if js.is_undefined(&classify) {
            return Ok(classify);
        }
        js.function(move |[status, detail, _]| js.invoke(&classify, &options, &[status, detail]))
    }

    fn codec(&self, request: J::Value) -> JsResult<J> {
        let js = self.js;
        let translate = js.get_static(&self.receiver, "translate")?;
        let prototype = js.get_static(self.hooks, "configuredPrototype")?;
        if !js.equal(&translate, &js.get_static(&prototype, "translate")?) {
            return Ok(js.undefined());
        }
        let translate = js.get(&js.get_static(&self.options, "protocol")?, "translate")?;
        let marker = super::super::http_surface::marker_of(js, &translate, self.hooks)?;
        let codec = if js.type_of(&marker) == Type::Function {
            js.invoke(&marker, &js.undefined(), &[request.clone(), self.dialect.clone()])?
        } else {
            marker
        };
        if js.is_undefined(&codec) {
            return Ok(codec);
        }
        let dialect = js.get_static(&codec, "dialect")?;
        let options = js.get_static(&request, "options")?;
        js.record_static(&[
            ("id", js.get_static(&codec, "id")?),
            (
                "dialect",
                if js.nullish(&dialect) {
                    self.dialect.clone()
                } else {
                    dialect
                },
            ),
            (
                "options",
                js.record_static(&[
                    ("outputFormat", js.get_static(&options, "outputFormat")?),
                    ("tools", js.get_static(&options, "tools")?),
                    ("thinkTags", js.get_static(&codec, "thinkTags")?),
                ])?,
            ),
        ])
    }
}

fn concat<J: Js>(js: J, value: J::Value, suffix: &str) -> JsResult<J> {
    js.call(&js.string(""), "concat", &[value, js.string(suffix)])
}

fn arg<J: Js>(js: J, args: &[J::Value], index: usize) -> J::Value {
    args.get(index).cloned().unwrap_or_else(|| js.undefined())
}
