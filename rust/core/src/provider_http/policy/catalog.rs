use super::{Fault, Host};
use serde_json::{Map, Value, json};

pub(super) fn dispatch(operation: &str, input: &Value, host: &mut Host<'_>) -> Result<Value, Fault> {
    let arg = |index: usize| input.get(index).unwrap_or(&Value::Null);
    if operation == "contextPolicy" {
        let mut info = arg(0).as_object().cloned().unwrap_or_default();
        return context(&mut info, arg(1), arg(2), input.get(3).filter(|v| !v.is_null()));
    }
    let resolved = matches!(operation, "resolvedModel" | "resolvedEmbedding");
    let selected = if resolved && arg(2).is_number() {
        host.call("findModel", json!([arg(2), arg(1)]))?
    } else if resolved {
        arg(2)
            .as_array()
            .into_iter()
            .flatten()
            .find(|entry| entry.get("id") == Some(arg(1)))
            .cloned()
            .unwrap_or(Value::Null)
    } else {
        arg(1).clone()
    };
    let model = &selected;
    let id = model.get("id").unwrap_or(arg(1));
    let mut info = metadata(arg(0), id, model);
    if matches!(operation, "embedding" | "resolvedEmbedding") {
        embedding(&mut info, model);
        return Ok(Value::Object(info));
    }
    modalities(&mut info, model);
    if !resolved {
        return Ok(Value::Object(info));
    }
    resolve(
        &mut info,
        model,
        input.get(3).filter(|v| !v.is_null()),
        input.get(4).filter(|v| !v.is_null()),
    )
}

fn metadata(provider: &Value, id: &Value, model: &Value) -> Map<String, Value> {
    let mut info = Map::new();
    info.insert("provider".into(), provider.clone());
    info.insert("id".into(), id.clone());
    info.insert("name".into(), present(model, "name").unwrap_or(id).clone());
    copy(&mut info, model, "description", "description");
    info
}

fn modalities(info: &mut Map<String, Value>, model: &Value) {
    for key in ["inputModalities", "outputModalities", "nativeTools"] {
        copy(info, model, key, key);
    }
}

#[cfg(any(
    feature = "wire-responses",
    feature = "wire-openai-chat-completions",
    feature = "wire-anthropic-messages",
    feature = "wire-gemini-interactions"
))]
pub(in crate::provider_http) fn resolve_model(
    provider: &str,
    model: &Value,
    tokens: Option<u32>,
    window: Option<u32>,
) -> Result<Value, Fault> {
    let mut info = metadata(&json!(provider), model.get("id").unwrap_or(&Value::Null), model);
    modalities(&mut info, model);
    resolve(
        &mut info,
        model,
        tokens.map(Value::from).as_ref(),
        window.map(Value::from).as_ref(),
    )
}

fn present<'a>(value: &'a Value, key: &str) -> Option<&'a Value> {
    value.get(key).filter(|v| !v.is_null())
}

fn copy(info: &mut Map<String, Value>, model: &Value, from: &str, to: &str) {
    if let Some(value) = model.get(from) {
        info.insert(to.to_owned(), value.clone());
    }
}

fn embedding(info: &mut Map<String, Value>, model: &Value) {
    for key in [
        "inputTypes",
        "representation",
        "dimensions",
        "defaultDimensions",
        "maxInputTokens",
        "maxBatchItems",
        "maxBatchTokens",
        "maxBatchBytes",
        "purposeHandling",
        "normalization",
        "compatibilityIdentity",
    ] {
        let capability = match model
            .get(key)
            .filter(|_| !matches!(key, "inputTypes" | "representation"))
        {
            Some(value) if key == "purposeHandling" && value.as_str() == Some("unsupported") => {
                json!({ "state": "unsupported" })
            }
            Some(value) => json!({ "state": "supported", "value": value }),
            None => json!({ "state": "unknown" }),
        };
        info.insert(key.into(), capability);
    }
}

fn resolve(
    info: &mut Map<String, Value>,
    model: &Value,
    route_tokens: Option<&Value>,
    route_window: Option<&Value>,
) -> Result<Value, Fault> {
    copy(info, model, "maxTokens", "maxOutputTokens");
    copy(info, model, "reasoning", "reasoning");
    let window = route_window_for(model, route_window);
    if let Some(window) = &window {
        info.insert("context".into(), json!({ "defaultContextWindow": window }));
    }
    let resolved = context(info, &Value::Null, model, None)?;
    let own_ceiling = model.get("maxTokens");
    let window = if window.is_none() && route_window.is_some() {
        own_ceiling
    } else {
        resolved.get("context").and_then(|ctx| ctx.get("contextWindow"))
    };
    let fits = |value: &&Value| window.is_none() || less(value, window.unwrap_or(&Value::Null));
    let max_tokens = present(model, "defaultMaxTokens")
        .or_else(|| own_ceiling.filter(fits))
        .or_else(|| route_tokens.filter(fits));
    if let Some(tokens) = max_tokens {
        info.insert("defaultMaxTokens".into(), tokens.clone());
    }
    Ok(Value::Object(std::mem::take(info)))
}

fn route_window_for(model: &Value, fallback: Option<&Value>) -> Option<Value> {
    let fallback = fallback?;
    if let Some(ceiling) = model.get("maxContextWindow") {
        let clamped = minimum(fallback, ceiling);
        let use_ceiling = model
            .get("defaultMaxTokens")
            .is_some_and(|own| !less(own, &clamped) && less(own, ceiling) && clamped.is_number());
        return Some(if use_ceiling { ceiling.clone() } else { clamped });
    }
    let declares_window = model.get("contextWindow").is_some() || model.get("defaultContextWindow").is_some();
    let declared_output = ["maxTokens", "defaultMaxTokens"]
        .iter()
        .filter_map(|field| present(model, field))
        .map(number)
        .fold(0.0, f64::max);
    (declares_window
        || number(fallback)
            .partial_cmp(&declared_output)
            .is_none_or(std::cmp::Ordering::is_gt))
    .then(|| fallback.clone())
}

fn number(value: &Value) -> f64 {
    value
        .as_f64()
        .unwrap_or_else(|| if value.is_null() { 0.0 } else { f64::NAN })
}

fn less(left: &Value, right: &Value) -> bool {
    number(left) < number(right)
}

fn minimum(left: &Value, right: &Value) -> Value {
    let a = number(left);
    let b = number(right);
    if a.is_nan() || b.is_nan() {
        json!("invalid number")
    } else if a < b {
        left.clone()
    } else {
        right.clone()
    }
}

fn context(
    info: &mut Map<String, Value>,
    policy: &Value,
    model: &Value,
    provider_override: Option<&Value>,
) -> Result<Value, Fault> {
    let initial = info.remove("context").unwrap_or_default();
    let default = present(model, "defaultContextWindow")
        .or_else(|| present(policy, "defaultContextWindow"))
        .or_else(|| initial.get("defaultContextWindow"));
    let known_max = present(policy, "maxContextWindow").or_else(|| initial.get("maxContextWindow"));
    let model_max = model.get("maxContextWindow");
    let max = match (known_max, model_max) {
        (Some(known), Some(model)) if !model.is_null() => Some(minimum(known, model)),
        (Some(known), _) => Some(known.clone()),
        (_, model) => model.cloned(),
    };
    let standard = present(model, "standardPriceInputTokens")
        .or_else(|| present(policy, "standardPriceInputTokens"))
        .or_else(|| initial.get("standardPriceInputTokens"));
    let window = present(model, "contextWindow")
        .or(provider_override)
        .or(default)
        .or_else(|| initial.get("contextWindow"));
    let fields = [
        ("contextWindow", window),
        ("defaultContextWindow", default),
        ("maxContextWindow", max.as_ref()),
        ("standardPriceInputTokens", standard),
    ];
    validate(&fields, [window, default], max.as_ref())?;
    if let Some(window) = window {
        let mut result = fields
            .into_iter()
            .filter_map(|(key, value)| Some((key.to_owned(), value?.clone())))
            .collect::<Map<_, _>>();
        if standard.is_some_and(|standard| less(standard, window)) {
            result.insert("pricingWarning".into(), json!("extended-context-may-cost-more"));
        }
        info.insert("context".into(), Value::Object(result));
    }
    Ok(Value::Object(info.clone()))
}

fn validate(fields: &[(&str, Option<&Value>)], windows: [Option<&Value>; 2], max: Option<&Value>) -> Result<(), Fault> {
    for (name, field) in fields {
        if field.is_some_and(|field| {
            !field
                .as_f64()
                .is_some_and(|n| n.fract() == 0.0 && n > 0.0 && n <= 9_007_199_254_740_991.0)
        }) {
            return Err(Fault::type_error(format!("{name} must be a positive safe integer")));
        }
    }
    if max.is_some_and(|max| windows.into_iter().flatten().any(|window| less(max, window))) {
        return Err(Fault::range("contextWindow exceeds maxContextWindow"));
    }
    Ok(())
}
