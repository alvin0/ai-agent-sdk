use super::super::values::{js_value, json_value, policy as dispatch};
use super::{default, freeze, legacy, provider, routes, setup};
use crate::js_glue::{Js, JsResult, Type, callback::callback_with};
use serde_json::Value;

pub(super) fn policy<J: Js>(js: J, hooks: &J::Value, operation: &str, [input, effects]: [J::Value; 2]) -> JsResult<J> {
    js.call(hooks, "policy", &[js.string(operation), input, effects])
}

pub(super) fn plugin<J: Js>(js: J, hooks: &J::Value, options: J::Value) -> JsResult<J> {
    let selection = composition(js, hooks, &options)?;
    let id = js.get(&selection, "id")?;
    let routes = routes(js, &options, &id)?;
    let display = || default(js, js.get(&options, "displayName")?, || Ok(js.string("OpenAI")));
    if !js.truthy(&js.get(&selection, "preferred")?) {
        let adapter = adapter(js, hooks, &options, false)?;
        return legacy(js, (id, display()?), routes, adapter);
    }
    let model = js.get(&options, "defaultModel")?;
    let name = if js.type_of(&model) == Type::String {
        model.clone()
    } else {
        js.null()
    };
    let target = policy(
        js,
        hooks,
        "defaultModel",
        [js.array(&[name, routes.clone()])?, js.undefined()],
    )?;
    let config = js.record(&[
        ("id", id),
        ("family", js.string("openai")),
        ("displayName", display()?),
        ("routes", routes),
    ])?;
    if !js.is_undefined(&model) {
        let model = if js.nullish(&target) {
            model
        } else {
            freeze(js, target)?
        };
        js.define(&config, "defaultModel", &model)?;
    }
    js.define(&config, "setup", &setup(js, hooks, options, adapter)?)?;
    js.call(hooks, "defineModelProviderPlugin", &[config])
}

fn composition<J: Js>(js: J, hooks: &J::Value, options: &J::Value) -> JsResult<J> {
    let source = options.clone();
    let identified =
        js.function(move |_| Ok(js.boolean(js.has(&source, "id")? || js.has(&source, "defaultModel")?)))?;
    let source = options.clone();
    let credential = js.function(move |_| {
        let name = match js.type_of(&js.get(&source, "apiKey")?) {
            Type::Function => "function",
            Type::String => "string",
            Type::Number => "number",
            Type::Boolean => "boolean",
            Type::Undefined => "undefined",
            _ => "object",
        };
        Ok(js.string(name))
    })?;
    let source = options.clone();
    let id = js.function(move |_| {
        if js.has(&source, "id")? {
            js.get(&source, "id")
        } else {
            Ok(js.undefined())
        }
    })?;
    let effects = js.record(&[("identified", identified), ("credential", credential), ("id", id)])?;
    policy(js, hooks, "composition", [js.null(), effects])
}

pub(super) fn adapter<J: Js>(js: J, hooks: &J::Value, options: &J::Value, composed: bool) -> JsResult<J> {
    let key = resolve(
        js,
        hooks,
        "openai.generationKey",
        (&Value::Null, |name: &str, _| match name {
            "promptCacheKey" => js.get_static(options, "promptCacheKey"),
            "compat" => js.opt_get_static(&js.get_static(options, "compat")?, "promptCacheKey"),
            "promptCaching" => Ok(js.boolean(js.equal(&js.get_static(options, "promptCaching")?, &js.boolean(true)))),
            "randomId" => random_id(js),
            _ => Err(js.error("TypeError", "Invalid key effect")),
        }),
    )?;
    let builder = Generation {
        js,
        hooks,
        options,
        composed,
    };
    let primary = builder.tree(&key)?;
    if js.type_of(&key) == Type::Null {
        return Ok(primary);
    }
    let secondary = builder.tree(&js.null())?;
    let reject = callback_with(js, hooks, |js, hooks, args| {
        let error = args.first().cloned().unwrap_or_else(|| js.undefined());
        if !js.is_instance(&error, &js.get(&hooks, "ModelError")?)? {
            return Ok(js.boolean(false));
        }
        let status = js.get(&js.get(&error, "failure")?, "status")?;
        let message = js.get(&error, "message")?;
        policy(
            js,
            &hooks,
            "generationFallback",
            [js.array(&[status, message])?, js.undefined()],
        )
    })?;
    js.construct(
        &js.get(hooks, "FieldFallbackAdapter")?,
        &[primary, secondary, js.record(&[("isFieldRejection", reject)])?],
    )
}

fn random_id<J: Js>(js: J) -> JsResult<J> {
    let uuid = js.opt_call(&js.global_value("crypto")?, "randomUUID", &[])?;
    default(js, uuid, || {
        let now = js.call(&js.global_value("Date")?, "now", &[])?;
        let radix = js.get(&js.get(&js.global_value("Number")?, "prototype")?, "toString")?;
        let suffix = js.invoke(&radix, &now, &[js.number(36.)])?;
        js.call(&js.string("sdk-"), "concat", &[suffix])
    })
}

// Execute the provider's existing policy without constructing a JS
// effects table. Keep the receiver and serialization key of object replies.
fn resolve<J: Js, F: FnMut(&str, Value) -> JsResult<J>>(
    js: J,
    hooks: &J::Value,
    operation: &str,
    (input, mut read): (&Value, F),
) -> JsResult<J> {
    let result = dispatch((js, hooks), operation, input, |kind, field| {
        let item = read(kind, field)?;
        match js.type_of(&item) {
            Type::Null | Type::Boolean | Type::Number | Type::String | Type::Undefined => json_value(js, item),
            _ => {
                let mut packet = json_value(js, js.record_static(&[("value", item)])?)?;
                Ok(packet.get_mut("value").map_or(Value::Null, Value::take))
            }
        }
    })?;
    js_value(js, &result)
}

fn index<J: Js>(js: J, value: &J::Value, index: J::Value) -> JsResult<J> {
    js.call(&js.global_value("Reflect")?, "get", &[value.clone(), index])
}

fn optional<J: Js>(js: J, value: J::Value) -> JsResult<J> {
    if js.is_undefined(&value) {
        js.array(&[])
    } else {
        js.array(&[value])
    }
}

struct Generation<'a, J: Js> {
    js: J,
    hooks: &'a J::Value,
    options: &'a J::Value,
    composed: bool,
}

impl<J: Js> Generation<'_, J> {
    fn tree(&self, key: &J::Value) -> JsResult<J> {
        let Self { js, hooks, options, .. } = *self;
        let api = js.get(options, "api")?;
        let models = js.get(options, "models")?;
        if !js.nullish(&models) && !super::super::values::is_array(js, &models)? {
            return Err(js.error("TypeError", "models?.some is not a function"));
        }
        let input = json_value(js, js.array(&[api, js.opt_get_static(&models, "length")?])?)?;
        let routes = resolve(
            js,
            hooks,
            "openai.generationRoutes",
            (&input, |kind: &str, i| {
                let row = index(js, &models, js_value(js, &i)?)?;
                match kind {
                    "id" => js.get_static(&row, "id"),
                    "api" => optional(js, js.get_static(&row, "api")?),
                    _ => Err(js.error("TypeError", "Invalid route effect")),
                }
            }),
        )?;
        let apis = js.get(&routes, "apis")?;
        let default_api = js.get(&routes, "defaultApi")?;
        let build = |api, models| self.build_wire(api, key, models);
        if !js.truthy(&apis) {
            return build(default_api, models);
        }
        let select = |field| {
            let indices = js.get(&routes, field)?;
            let source = models.clone();
            let select = js.function(move |[i, _, _]| index(js, &source, i))?;
            js.call(&indices, "map", &[select])
        };
        let primary = build(js.string("responses"), select("responses")?)?;
        let secondary = build(js.string("chat-completions"), select("chat")?)?;
        js.construct(
            &js.get(hooks, "OpenAiDualApiAdapter")?,
            &[primary, secondary, js.new_instance("Map", &[apis])?, default_api],
        )
    }

    fn build_wire(&self, api: J::Value, key: &J::Value, models: J::Value) -> JsResult<J> {
        let Self {
            js,
            hooks,
            options,
            composed,
        } = *self;
        let name = default(js, js.get(options, "displayName")?, || Ok(js.string("OpenAI")))?;
        let chat = policy(js, hooks, "generationIsChat", [api.clone(), js.undefined()])?;
        let (dialect, protocol) = if js.truthy(&chat) {
            let tags = self.think_tags()?;
            let dialect = self.dialect(&api, key)?;
            let protocol = if js.truthy(&tags) {
                js.get(hooks, "openAiChatCompletionsProtocol")?
            } else {
                js.call(
                    hooks,
                    "createOpenAiChatCompletionsProtocol",
                    &[js.record(&[("thinkTags", js.boolean(false))])?],
                )?
            };
            (dialect, protocol)
        } else {
            (self.dialect(&api, key)?, js.get(hooks, "openAiResponsesProtocol")?)
        };
        let config = js.record(&[("displayName", name), ("dialect", dialect), ("protocol", protocol)])?;
        js.spread(&config, shared(js, hooks, options, models)?)?;
        if let Some(http) = super::super::copilot_factory::resolve(js, hooks)? {
            return super::super::configuration::adapter::owned::openai(js, &http, config, composed);
        }
        provider(js, hooks, config, composed)
    }

    fn dialect(&self, api: &J::Value, key: &J::Value) -> JsResult<J> {
        let Self { js, hooks, options, .. } = *self;
        let input = json_value(js, js.array(&[api.clone(), key.clone()])?)?;
        resolve(
            js,
            hooks,
            "openai.generationDialect",
            (&input, |kind: &str, field| match kind {
                "compat" => {
                    let compat = js.get_static(options, "compat")?;
                    let value = if js.nullish(&compat) {
                        js.undefined()
                    } else {
                        index(js, &compat, js_value(js, &field)?)?
                    };
                    optional(js, value)
                }
                "store" => optional(js, js.get_static(options, "store")?),
                _ => Err(js.error("TypeError", "Invalid dialect effect")),
            }),
        )
    }

    fn think_tags(&self) -> JsResult<J> {
        let Self { js, hooks, options, .. } = *self;
        let source = options.clone();
        let tags = js.function(move |_| js.opt_get(&js.get(&source, "compat")?, "thinkTags"))?;
        let source = options.clone();
        let hostname = js.function(move |_| {
            let base = js.get(&source, "baseUrl")?;
            if js.is_undefined(&base) {
                return Ok(js.string("api.openai.com"));
            }
            match js.new_instance("URL", &[base]).and_then(|url| js.get(&url, "hostname")) {
                Ok(hostname) => Ok(hostname),
                Err(error) => {
                    js.caught(error)?;
                    Ok(js.string(""))
                }
            }
        })?;
        let effects = js.record(&[("thinkTags", tags), ("hostname", hostname)])?;
        policy(js, hooks, "generationThinkTags", [js.null(), effects])
    }
}

fn set_present<J: Js>(js: J, target: &J::Value, options: &J::Value, (field, key): (&str, &str)) -> JsResult<J, ()> {
    if !js.is_undefined(&js.get(options, field)?) {
        js.set(target, key, &js.get(options, field)?)?;
    }
    Ok(())
}

fn shared<J: Js>(js: J, hooks: &J::Value, options: &J::Value, models: J::Value) -> JsResult<J> {
    let base = default(js, js.get(options, "baseUrl")?, || js.get(hooks, "OPENAI_BASE_URL"))?;
    let auth = js.record(&[
        ("kind", js.string("bearer")),
        ("token", js.get(options, "apiKey")?),
        ("label", js.string("the `apiKey` option")),
    ])?;
    let headers = js.get(options, "headers")?;
    let standard = js.object()?;
    set_present(js, &standard, options, ("organization", "openai-organization"))?;
    set_present(js, &standard, options, ("project", "openai-project"))?;
    let headers = js.call(hooks, "endpointHeaders", &[headers, standard])?;
    let config = js.record(&[("baseUrl", base), ("auth", auth), ("headers", headers)])?;
    if !js.is_undefined(&models) {
        js.define(&config, "models", &models)?;
    }
    for field in [
        "path",
        "query",
        "body",
        "transformRequest",
        "requestLogger",
        "responseLogger",
        "defaultMaxTokens",
        "defaultContextWindow",
        "streamIdleTimeoutMs",
        "retryPolicy",
        "allowInsecureHttp",
        "requestTimeoutMs",
        "maxRequestBytes",
        "maxResponseBytes",
        "maxResponseChunks",
        "maxSseEvents",
        "maxSseEventChars",
        "maxErrorBodyBytes",
        "requestLoggerTimeoutMs",
        "fetch",
    ] {
        set_present(js, &config, options, (field, field))?;
    }
    Ok(config)
}
