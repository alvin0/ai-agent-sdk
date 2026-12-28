use super::values::freeze;
use crate::js_glue::{Js, JsResult, Type, callback::callback_with};
use std::slice::from_ref;

pub(super) fn dispatch<J: Js>(js: J, action: &str, options: J::Value, hooks: J::Value) -> JsResult<J> {
    if action == "anthropicAdapter" {
        return adapter(js, &hooks, &options, false);
    }
    let runtime = js.call(&hooks, "rust", &[])?;
    let explicit = js.has(&options, "id")? || js.has(&options, "defaultModel")?;
    let captured = options.clone();
    let credential = js.function(move |_| {
        js.record(&[(
            "function",
            js.boolean(js.type_of(&js.get(&captured, "apiKey")?) == Type::Function),
        )])
    })?;
    let effects = js.record(&[("credential", credential)])?;
    let composed = js.call(
        &runtime,
        "policy",
        &[js.string("anthropic.runtimePlugin"), js.boolean(explicit), effects],
    )?;
    plugin(js, &hooks, options, js.truthy(&composed))
}

fn policy<J: Js>(js: J, hooks: &J::Value, operation: &str, input: J::Value) -> JsResult<J> {
    js.call(&js.call(hooks, "rust", &[])?, "policy", &[js.string(operation), input])
}

fn adapter<J: Js>(js: J, hooks: &J::Value, options: &J::Value, composed: bool) -> JsResult<J> {
    if js.is_undefined(options) {
        return Err(js.error(
            "TypeError",
            "Cannot read properties of undefined (reading 'displayName')",
        ));
    }
    let build = |fallback| {
        let configured = configuration(js, hooks, options, fallback)?;
        let create = if composed {
            "createRuntimeHttpProvider"
        } else {
            "createHttpProvider"
        };
        js.call(hooks, create, &[configured])
    };
    let primary = build(false)?;
    let caching = policy(js, hooks, "anthropic.caching", js.get(options, "promptCaching")?)?;
    if !js.truthy(&caching) {
        return Ok(primary);
    }
    let secondary = build(true)?;
    let reject = callback_with(js, hooks, |js, hooks, args| {
        let error = args.first().cloned().unwrap_or_else(|| js.undefined());
        if !js.is_instance(&error, &js.get(&hooks, "ModelError")?)? {
            return Ok(js.boolean(false));
        }
        let failure = js.get(&error, "failure")?;
        let input = js.record(&[
            ("status", js.get(&failure, "status")?),
            ("message", js.get(&error, "message")?),
        ])?;
        policy(js, &hooks, "anthropic.cacheRejection", input)
    })?;
    js.construct(
        &js.get(hooks, "FieldFallbackAdapter")?,
        &[primary, secondary, js.record(&[("isFieldRejection", reject)])?],
    )
}

fn configuration<J: Js>(js: J, hooks: &J::Value, options: &J::Value, fallback: bool) -> JsResult<J> {
    let runtime = js.call(hooks, "rust", &[])?;
    let source = js.call(
        &runtime,
        "configuration",
        &[js.string("anthropic.generation"), options.clone(), js.boolean(fallback)],
    )?;
    let config = js.object()?;
    js.spread(&config, source.clone())?;
    js.set(&config, "protocol", &js.get(hooks, "anthropicMessagesProtocol")?)?;
    let original_dialect = js.get(&source, "dialect")?;
    let dialect = js.object()?;
    js.spread(&dialect, original_dialect.clone())?;
    let mut budgets = js.get(&original_dialect, "budgets")?;
    if js.nullish(&budgets) {
        budgets = js.get(hooks, "DEFAULT_THINKING_BUDGETS")?;
    }
    js.set(&dialect, "budgets", &budgets)?;
    js.set(&config, "dialect", &dialect)?;
    let headers = js.call(hooks, "endpointHeaders", &[js.get(&source, "headers")?])?;
    js.set(&config, "headers", &headers)?;
    let describe = callback_with(js, hooks, describe_model)?;
    js.set(&config, "describeModel", &describe)?;
    Ok(config)
}

fn describe_model<J: Js>(js: J, hooks: J::Value, args: &[J::Value]) -> JsResult<J> {
    let info = args.first().cloned().unwrap_or_else(|| js.undefined());
    let output = js.object()?;
    js.spread(&output, info.clone())?;
    let mut reasoning = js.get(&info, "reasoning")?;
    if js.nullish(&reasoning) {
        let dialect = args.get(1).cloned().unwrap_or_else(|| js.undefined());
        let budgets = js.get(&dialect, "budgets")?;
        let entries = js.call(&js.global_value("Object")?, "entries", from_ref(&budgets))?;
        let format = js.function(move |[id, _, _]| {
            let budget = js.call(&js.global_value("Reflect")?, "get", &[budgets.clone(), id])?;
            js.opt_call(&budget, "toLocaleString", &[])
        })?;
        reasoning = js.call(
            &js.call(&hooks, "rust", &[])?,
            "policy",
            &[
                js.string("anthropic.reasoning"),
                entries,
                js.record(&[("format", format)])?,
            ],
        )?;
    }
    js.set(&output, "reasoning", &reasoning)?;
    Ok(output)
}

fn plugin<J: Js>(js: J, hooks: &J::Value, options: J::Value, composed: bool) -> JsResult<J> {
    let family = js.string("anthropic");
    let mut id = if composed {
        js.get(&options, "id")?
    } else {
        family.clone()
    };
    if js.nullish(&id) {
        id = family.clone();
    }
    let routes = js.get(&options, "routes")?;
    let routes = if js.nullish(&routes) {
        js.array(from_ref(&id))?
    } else {
        js.call(&js.global_value("Array")?, "from", &[routes])?
    };
    let routes = freeze(js, routes)?;
    let legacy = if composed {
        None
    } else {
        Some(adapter(js, hooks, &options, false)?)
    };
    let mut name = js.get(&options, "displayName")?;
    if js.nullish(&name) {
        name = js.string("Anthropic");
    }
    let definition = js.record(&[("id", id), ("displayName", name)])?;
    if let Some(adapter) = legacy {
        let setup = callback_with(js, &js.array(&[routes, adapter])?, |js, state, args| {
            let registrar = args.first().cloned().unwrap_or_else(|| js.undefined());
            js.call(
                &registrar,
                "registerAdapter",
                &[js.get(&state, "0")?, js.get(&state, "1")?],
            )?;
            Ok(js.undefined())
        })?;
        js.define(&definition, "setup", &setup)?;
        return freeze(js, definition);
    }
    js.define(&definition, "family", &family)?;
    js.define(&definition, "routes", &routes)?;
    let model = js.get(&options, "defaultModel")?;
    if !js.is_undefined(&model) {
        let model = default_model(js, hooks, model, routes)?;
        js.define(&definition, "defaultModel", &model)?;
    }
    let setup = callback_with(js, &js.array(&[hooks.clone(), options])?, |js, state, args| {
        let registrar = args.first().cloned().unwrap_or_else(|| js.undefined());
        let provider = adapter(js, &js.get(&state, "0")?, &js.get(&state, "1")?, true)?;
        let remove = js.call(&registrar, "registerAdapter", &[provider])?;
        callback_with(js, &remove, |js, remove, _| {
            js.invoke(&remove, &js.undefined(), &[])?;
            Ok(js.undefined())
        })
    })?;
    js.define(&definition, "setup", &setup)?;
    js.call(hooks, "defineModelProviderPlugin", &[definition])
}

fn default_model<J: Js>(js: J, hooks: &J::Value, model: J::Value, routes: J::Value) -> JsResult<J> {
    if js.type_of(&model) != Type::String {
        return Ok(model);
    }
    let input = js.record(&[("name", js.string("Anthropic")), ("model", model), ("routes", routes)])?;
    freeze(js, policy(js, hooks, "anthropic.defaultModel", input)?)
}
