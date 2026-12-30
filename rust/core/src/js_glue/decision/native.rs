use super::{Decision, Js, JsResult, Type, argument, nullish, promise, runtime::array_from};
use crate::js_glue::promise::Scope;

impl<J: Js> Decision<J> {
    pub(super) fn provider_create(&self, kind: J::Value, options: J::Value) -> JsResult<J> {
        let js = self.js;
        let typesafe = self.is_typesafe(&kind);
        let label = js.string(if typesafe { "TypeSafe" } else { "OpenAI Decisions" });
        let url = nullish(js, js.get(&options, "baseUrl")?, || {
            js.string(if typesafe {
                crate::decision::client::TYPESAFE_ROOT
            } else {
                crate::provider_openai::constants::OPENAI_BASE_URL
            })
        });
        let url = js.new_instance("URL", &[url])?;
        let valid = valid_url(js, &url, &options)?;
        let config = self.provider_config(&kind, &options, (&url, valid))?;
        let credential = self.capture_credential(js.get(&options, "apiKey")?, label.clone())?;
        let fetch = js.get(&options, "fetch")?;
        let fetch = if js.nullish(&fetch) {
            js.global_value("fetch")?
        } else {
            fetch
        };
        let headers = self.provider_headers(&kind, js.get(&options, "headers")?, false)?;
        let host = js.record(&[
            ("label", label),
            ("baseUrl", js.get(&config, "baseUrl")?),
            ("credential", credential),
            ("fetch", fetch),
            ("headers", headers),
            ("timeout", js.get(&config, "requestTimeoutMs")?),
            ("maxResponse", js.get(&config, "maxResponseBytes")?),
            ("readUsage", js.function(move |_| Ok(js.undefined()))?),
        ])?;
        let safety = js.get(&options, "safetyIdentifier")?;
        let retry = if js.is_undefined(&js.get(&options, "retryPolicy")?) {
            js.undefined()
        } else {
            let name = if typesafe {
                "typesafe.retryPolicy"
            } else {
                "openaiDecisions.retryPolicy"
            };
            self.hook(
                "resolveRetryPolicy",
                &[js.get(&options, "retryPolicy")?, js.string(name)],
            )?
        };
        js.record(&[
            ("kind", kind),
            ("config", config),
            ("host", host),
            ("retry", retry),
            ("safetyIdentifier", safety),
        ])
    }

    fn provider_config(&self, kind: &J::Value, options: &J::Value, (url, valid): (&J::Value, bool)) -> JsResult<J> {
        let js = self.js;
        let plan = js.record(&[("url", js.get(url, "href")?), ("validUrl", js.boolean(valid))])?;
        for key in [
            "requestTimeoutMs",
            "maxRequestBytes",
            "maxResponseBytes",
            "safetyIdentifier",
        ] {
            js.define(&plan, key, &js.get(options, key)?)?;
        }
        self.freeze_json(self.provider_policy(kind, "providerConfig", plan)?)
    }

    pub(super) fn provider(&self, method: &str, state: J::Value, args: &[J::Value]) -> JsResult<J> {
        let js = self.js;
        if method == "nativeRetry" {
            return js.get(&state, "retry");
        }
        let driver = self.clone();
        let first = argument(js, args, 0);
        let second = argument(js, args, 1);
        let third = argument(js, args, 2);
        let fourth = argument(js, args, 3);
        let method = method.to_owned();
        promise(js, |scope| async move {
            match method.as_str() {
                "nativeResolve" => driver.provider_model(&state, first, second),
                "nativeList" => driver.provider_list(scope, &state, (first, second)).await,
                "nativePrepare" => {
                    driver
                        .provider_prepare(&scope, &state, [first, second, third, fourth])
                        .await
                }
                "nativeEvaluate" => {
                    let headers = driver.invocation_headers(&state, &second)?;
                    let captured = driver.provider_capture(&state, &first, headers)?;
                    driver.provider_evaluate(scope, &state, (captured, second)).await
                }
                _ => Err(js.error("TypeError", "Unknown decision provider operation")),
            }
        })
    }

    fn capture_credential(&self, input: J::Value, label: J::Value) -> JsResult<J> {
        let js = self.js;
        if js.type_of(&input) == Type::String {
            return self.hook("assertUsableApiKey", &[input, label, js.string("apiKey")]);
        }
        let compatible = js.equal(&js.opt_get(&input, "kind")?, &js.string("credential-source"))
            && js.equal(
                &js.get(&input, "apiVersion")?,
                &js.get(&js.get(&self.api, "hooks")?, "credentialVersion")?,
            )
            && js.type_of(&js.get(&input, "resolve")?) == Type::Function;
        if !compatible {
            let label = js.text(&label).unwrap_or_default();
            return Err(js.error("Error", &format!("{label} requires a compatible credential source")));
        }
        let resolve = js.call(&js.get(&input, "resolve")?, "bind", &[input])?;
        let data = js.record(&[("resolve", resolve), ("label", label)])?;
        self.method(&data, |driver, data, args| {
            let js = driver.js;
            let signal = argument(js, args, 0);
            let logger = argument(js, args, 1);
            promise(js, |scope| async move {
                let invocation = js.record(&[("signal", signal), ("logger", logger)])?;
                let key = scope
                    .wait_result(js.invoke(&js.get(&data, "resolve")?, &js.undefined(), &[invocation]))
                    .await?;
                driver.hook(
                    "assertUsableApiKey",
                    &[key, js.get(&data, "label")?, js.string("credential source")],
                )
            })
        })
    }

    fn provider_policy(&self, kind: &J::Value, operation: &str, input: J::Value) -> JsResult<J> {
        self.js.set(&input, "kind", kind)?;
        self.policy(operation, input)
    }

    fn is_typesafe(&self, kind: &J::Value) -> bool {
        self.js.equal(kind, &self.js.string("typesafe"))
    }

    fn provider_headers(&self, kind: &J::Value, source: J::Value, body_override: bool) -> JsResult<J> {
        let js = self.js;
        let mut headers = js.array(&[])?;
        let mut invalid = false;
        if !body_override && self.is_typesafe(kind) {
            let read = || {
                let headers = js.new_instance("Headers", &[source])?;
                array_from(js, js.call(&headers, "entries", &[])?)
            };
            match read() {
                Ok(value) => headers = value,
                Err(error) => {
                    let _ = js.caught(error);
                    invalid = true;
                }
            }
        } else if !body_override {
            let source = if js.nullish(&source) { js.object()? } else { source };
            let entries = js.call(&js.global_value("Object")?, "entries", &[source])?;
            normalize_header_values(js, &entries)?;
            headers = entries;
        }
        self.freeze(self.provider_policy(
            kind,
            "providerHeaders",
            js.record(&[
                ("headers", headers),
                ("invalidHeaders", js.boolean(invalid)),
                ("bodyOverride", js.boolean(body_override)),
            ])?,
        )?)
    }

    fn invocation_headers(&self, state: &J::Value, context: &J::Value) -> JsResult<J> {
        let js = self.js;
        let options = js.opt_get(context, "providerOptions")?;
        let source = js.opt_get(&options, "headers")?;
        let body = js.opt_get(&options, "body")?;
        let override_body = !js.is_undefined(&body) && {
            let keys = js.call(&js.global_value("Object")?, "keys", &[js.get(&options, "body")?])?;
            js.truthy(&js.get(&keys, "length")?)
        };
        self.provider_headers(&js.get(state, "kind")?, source, override_body)
    }

    fn provider_model(&self, state: &J::Value, provider: J::Value, model: J::Value) -> JsResult<J> {
        let js = self.js;
        let kind = js.get(state, "kind")?;
        self.freeze_json(self.provider_policy(
            &kind,
            "providerCatalog",
            js.record(&[("provider", provider), ("model", model)])?,
        )?)
    }

    async fn provider_list(
        &self,
        scope: Scope<J>,
        state: &J::Value,
        (provider, signal): (J::Value, J::Value),
    ) -> JsResult<J> {
        let js = self.js;
        let kind = js.get(state, "kind")?;
        let value = if self.is_typesafe(&kind) {
            let request = js.record(&[
                ("provider", provider.clone()),
                ("model", js.string("catalog")),
                ("path", js.string("models")),
                ("body", js.undefined()),
                ("callerSignal", signal),
            ])?;
            let native = js.record(&[("kind", kind.clone())])?;
            let response = scope
                .wait_result(self.http_dispatch(js.get(state, "host")?, request, native))
                .await?;
            js.get(&response, "value")?
        } else {
            js.undefined()
        };
        self.freeze_json(self.provider_policy(
            &kind,
            "providerCatalog",
            js.record(&[("provider", provider), ("value", value)])?,
        )?)
    }

    async fn provider_prepare(
        &self,
        scope: &Scope<J>,
        state: &J::Value,
        [provider, model, _, context]: [J::Value; 4],
    ) -> JsResult<J> {
        let js = self.js;
        let headers = self.invocation_headers(state, &context)?;
        let owner = js.get(state, "owner")?;
        let info = scope
            .wait_result(js.call(&owner, "resolveModel", &[provider.clone(), model.clone()]))
            .await?;
        let data = js.record(&[
            ("state", state.clone()),
            ("headers", headers),
            ("context", context),
            ("provider", provider),
            ("model", model),
        ])?;
        let evaluate = self.method(&data, |driver, data, args| {
            driver.provider_prepared(&data, argument(driver.js, args, 0), argument(driver.js, args, 1))
        })?;
        self.freeze(js.record(&[("model", info), ("evaluate", evaluate)])?)
    }

    fn provider_prepared(&self, data: &J::Value, request: J::Value, mut context: J::Value) -> JsResult<J> {
        let js = self.js;
        let prior_context = js.get(data, "context")?;
        if js.is_undefined(&context) {
            context = prior_context.clone();
        }
        let state = js.get(data, "state")?;
        let label = if self.is_typesafe(&js.get(&state, "kind")?) {
            "TypeSafe "
        } else {
            "OpenAI "
        };
        self.prepared_target(data, &request, label)?;
        let mut captured = js.get(data, "captured")?;
        if js.is_undefined(&captured) {
            let headers = if js.equal(&context, &prior_context) {
                js.get(data, "headers")?
            } else {
                self.invocation_headers(&state, &context)?
            };
            captured = self.provider_capture(&state, &request, headers)?;
            js.set(data, "captured", &captured)?;
            js.set(data, "request", &request)?;
        }
        let driver = self.clone();
        promise(js, |scope| async move {
            driver.provider_evaluate(scope, &state, (captured, context)).await
        })
    }

    fn provider_capture(&self, state: &J::Value, request: &J::Value, headers: J::Value) -> JsResult<J> {
        let js = self.js;
        let kind = js.get(state, "kind")?;
        let typesafe = self.is_typesafe(&kind);
        let identifier = |name| {
            let value = js.get(request, name)?;
            if typesafe && js.type_of(&value) == Type::String {
                js.get(request, name)
            } else {
                Ok(value)
            }
        };
        let provider = identifier("provider")?;
        let model = identifier("model")?;
        self.provider_policy(
            &kind,
            "providerTarget",
            js.record(&[("provider", provider.clone()), ("model", model.clone())])?,
        )?;
        let config = js.get(state, "config")?;
        let input = self.snapshot_input(request.clone(), js.get(&config, "capabilities")?)?;
        let plan = js.record(&[
            ("provider", provider.clone()),
            (
                "model",
                if typesafe {
                    js.get(request, "model")?
                } else {
                    model.clone()
                },
            ),
            ("state", js.get(&input, "state")?),
            ("questions", js.get(&input, "questions")?),
            ("timeoutMs", js.get(&input, "timeoutMs")?),
            ("safetyIdentifier", js.get(state, "safetyIdentifier")?),
        ])?;
        js.spread(&plan, config)?;
        let value = self.provider_policy(&kind, "providerPlan", plan)?;
        let (provider, model) = if typesafe {
            (js.get(request, "provider")?, js.get(request, "model")?)
        } else {
            (provider, model)
        };
        for (key, item) in [
            ("provider", provider),
            ("model", model),
            ("input", input),
            ("headers", headers),
        ] {
            js.set(&value, key, &item)?;
        }
        Ok(value)
    }

    async fn provider_evaluate(
        &self,
        scope: Scope<J>,
        state: &J::Value,
        (captured, context): (J::Value, J::Value),
    ) -> JsResult<J> {
        let js = self.js;
        let input = js.get(&captured, "input")?;
        let target = js.record(&[
            ("provider", js.get(&captured, "provider")?),
            ("model", js.get(&captured, "model")?),
            ("path", js.get(&captured, "path")?),
            ("body", js.get(&captured, "body")?),
            ("timeout", js.get(&captured, "timeout")?),
            ("callerSignal", js.get(&input, "signal")?),
            ("context", context),
            ("publicHeaders", js.get(&captured, "headers")?),
        ])?;
        let kind = js.get(state, "kind")?;
        let questions = js.get(&input, "questions")?;
        let native = js.record(&[("kind", kind.clone()), ("questions", questions.clone())])?;
        let response = scope
            .wait_result(self.http_dispatch(js.get(state, "host")?, target, native))
            .await?;
        let precision = if self.is_typesafe(&kind) {
            js.string("hundredths")
        } else {
            js.undefined()
        };
        self.adopt_result(js.get(&response, "value")?, questions, precision)
    }
}

fn valid_url<J: Js>(js: J, url: &J::Value, options: &J::Value) -> JsResult<J, bool> {
    for key in ["username", "password", "search", "hash"] {
        if js.truthy(&js.get(url, key)?) {
            return Ok(false);
        }
    }
    let protocol = js.get(url, "protocol")?;
    let insecure =
        js.equal(&protocol, &js.string("http:")) && js.equal(&js.get(options, "allowInsecureHttp")?, &js.boolean(true));
    let scheme = js.text(&protocol).unwrap_or_default();
    Ok(crate::decision::client::valid_root(&scheme, false, insecure))
}

fn normalize_header_values<J: Js>(js: J, entries: &J::Value) -> JsResult<J, ()> {
    for pair in js.elements(entries)? {
        if js.type_of(&js.get(&pair, "1")?) != Type::String {
            js.set(&pair, "1", &js.null())?;
        }
    }
    Ok(())
}
