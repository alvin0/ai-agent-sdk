use crate::provider_http::policy::{Fault, Host};
use serde_json::{Map, Value, json};

pub(super) fn decode(body: &Value, host: &mut Host<'_>) -> Result<Value, Fault> {
    let source = body
        .as_object()
        .ok_or_else(|| Fault::type_error("Codex usage response must be a JSON object"))?;
    let mut output = Map::new();
    output.insert("source".into(), json!("usage-endpoint"));
    output.insert("observedAt".into(), host.call("observedAt", Value::Null)?);
    put(&mut output, "planType", text(source.get("plan_type")).cloned());
    for (wire, name) in [
        ("rate_limit", "rateLimit"),
        ("code_review_rate_limit", "codeReviewRateLimit"),
    ] {
        put(&mut output, name, rate(source.get(wire), host)?);
    }
    let mut extra = Vec::new();
    for entry in source
        .get("additional_rate_limits")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let metered = text(entry.get("metered_limit_name"));
        if let Some(name) = text(entry.get("limit_name")).or(metered) {
            let mut output = Map::from_iter([("name".into(), name.clone())]);
            put(&mut output, "meteredName", metered.cloned());
            put(&mut output, "rateLimit", rate(entry.get("rate_limit"), host)?);
            extra.push(Value::Object(output));
        }
    }
    output.insert("additionalRateLimits".into(), Value::Array(extra));
    put(
        &mut output,
        "credits",
        source.get("credits").and_then(Value::as_object).map(credits),
    );
    let mut models = Map::new();
    if let Some(source) = source.get("model_usage").and_then(Value::as_object) {
        for (key, model) in source
            .iter()
            .filter(|(key, model)| !key.is_empty() && model.is_object())
        {
            let mut availability = Map::new();
            put(&mut availability, "available", boolean(model.get("available")));
            put(&mut availability, "availableAt", date(model.get("available_at"), host)?);
            models.insert(key.clone(), Value::Object(availability));
        }
    }
    output.insert("models".into(), Value::Object(models));
    put(
        &mut output,
        "limitReachedType",
        text(source.get("rate_limit_reached_type")).cloned(),
    );
    put(
        &mut output,
        "spendControlReached",
        boolean(body.pointer("/spend_control/reached")),
    );
    Ok(Value::Object(output))
}

fn put(map: &mut Map<String, Value>, key: &str, value: Option<Value>) {
    if let Some(value) = value {
        map.insert(key.into(), value);
    }
}

fn text(input: Option<&Value>) -> Option<&Value> {
    input.filter(|value| value.as_str().is_some_and(|text| !text.is_empty()))
}

fn boolean(input: Option<&Value>) -> Option<Value> {
    input.filter(|value| value.is_boolean()).cloned()
}

fn finite(input: Option<&Value>) -> Option<Value> {
    input
        .filter(|value| value.as_f64().is_some_and(f64::is_finite))
        .cloned()
}

fn date(value: Option<&Value>, host: &mut Host<'_>) -> Result<Option<Value>, Fault> {
    let input = match value {
        Some(Value::Number(number)) => json!(number.as_f64().unwrap_or_default() * 1_000.0),
        Some(Value::String(text)) if !text.is_empty() => host.call("parseDate", json!(text))?,
        _ => return Ok(None),
    };
    if input.as_f64().is_some_and(|ms| ms > 0.0 && ms <= 8.64e15) {
        return host.call("formatDate", input).map(Some);
    }
    Ok(None)
}

fn credits(input: &Map<String, Value>) -> Value {
    let mut output = Map::new();
    for (wire, name) in [
        ("has_credits", "hasCredits"),
        ("unlimited", "unlimited"),
        ("overage_limit_reached", "overageLimitReached"),
    ] {
        put(&mut output, name, boolean(input.get(wire)));
    }
    put(&mut output, "balance", text(input.get("balance")).cloned());
    Value::Object(output)
}

fn rate(input: Option<&Value>, host: &mut Host<'_>) -> Result<Option<Value>, Fault> {
    let Some(value) = input.filter(|value| value.is_object()) else {
        return Ok(None);
    };
    let mut output = Map::new();
    put(&mut output, "allowed", boolean(value.get("allowed")));
    put(&mut output, "limitReached", boolean(value.get("limit_reached")));
    for (wire, name) in [("primary_window", "primary"), ("secondary_window", "secondary")] {
        let Some(window) = value.get(wire) else { continue };
        if let Some(used) = finite(window.get("used_percent")) {
            let mut fields = usage_window(used);
            put(&mut fields, "windowSeconds", finite(window.get("limit_window_seconds")));
            put(
                &mut fields,
                "resetAfterSeconds",
                finite(window.get("reset_after_seconds")),
            );
            put(&mut fields, "resetsAt", date(window.get("reset_at"), host)?);
            output.insert(name.into(), Value::Object(fields));
        }
    }
    Ok(Some(Value::Object(output)))
}

fn usage_window(used: Value) -> Map<String, Value> {
    let remaining = ((100.0 - used.as_f64().unwrap_or_default()) * 1e6).round() / 1e6;
    Map::from_iter([
        ("usedPercent".into(), used),
        ("remainingPercent".into(), json!(remaining.clamp(0.0, 100.0))),
    ])
}

pub(super) fn headers(host: &mut Host<'_>) -> Result<Value, Fault> {
    let primary = header_window(host, "x-codex-primary")?;
    let secondary = header_window(host, "x-codex-secondary")?;
    let plan = host.call("header", json!("x-codex-plan-type"))?;
    let plan = text(Some(&plan));
    if primary.is_none() && secondary.is_none() && plan.is_none() {
        return Ok(Value::Null);
    }
    let mut output = Map::from_iter([
        ("source".into(), json!("response-headers")),
        ("observedAt".into(), host.call("observedAt", Value::Null)?),
        ("additionalRateLimits".into(), json!([])),
        ("models".into(), json!({})),
    ]);
    put(&mut output, "planType", plan.cloned());
    let mut rate = Map::new();
    put(&mut rate, "primary", primary);
    put(&mut rate, "secondary", secondary);
    if !rate.is_empty() {
        output.insert("rateLimit".into(), Value::Object(rate));
    }
    let mut credits = Map::new();
    for (name, key) in [
        ("hasCredits", "x-codex-credits-has-credits"),
        ("unlimited", "x-codex-credits-unlimited"),
    ] {
        let value = host.call("header", json!(key))?;
        let value = value.as_str().unwrap_or_default();
        let value = crate::provider_http::policy::js_trim(value);
        if value.eq_ignore_ascii_case("true") {
            credits.insert(name.into(), json!(true));
        } else if value.eq_ignore_ascii_case("false") {
            credits.insert(name.into(), json!(false));
        }
    }
    put(
        &mut credits,
        "balance",
        text(Some(&host.call("header", json!("x-codex-credits-balance"))?)).cloned(),
    );
    if !credits.is_empty() {
        output.insert("credits".into(), Value::Object(credits));
    }
    put(
        &mut output,
        "activeLimit",
        text(Some(&host.call("header", json!("x-codex-active-limit"))?)).cloned(),
    );
    Ok(Value::Object(output))
}

fn header_window(host: &mut Host<'_>, prefix: &str) -> Result<Option<Value>, Fault> {
    let used = host.call("headerNumber", json!(format!("{prefix}-used-percent")))?;
    let Some(percentage) = used.as_f64() else {
        return Ok(None);
    };
    let minutes = host
        .call("headerNumber", json!(format!("{prefix}-window-minutes")))?
        .as_f64()
        .unwrap_or_default();
    let reset = host.call("headerNumber", json!(format!("{prefix}-reset-at")))?;
    let resets_at = date(Some(&reset), host)?;
    if minutes <= 0.0 && resets_at.is_none() && percentage == 0.0 {
        return Ok(None);
    }
    let mut window = usage_window(used);
    if minutes > 0.0 {
        window.insert("windowSeconds".into(), json!(minutes * 60.0));
    }
    let after = host.call("headerNumber", json!(format!("{prefix}-reset-after-seconds")))?;
    put(&mut window, "resetAfterSeconds", finite(Some(&after)));
    put(&mut window, "resetsAt", resets_at);
    Ok(Some(Value::Object(window)))
}

pub(super) fn path(input: &Value) -> String {
    let path = input
        .get(0)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .trim_end_matches('/');
    let host = input.get(1).and_then(Value::as_str).unwrap_or_default();
    for (index, _) in path.match_indices("/backend-api") {
        if path
            .get(index + "/backend-api".len()..)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
        {
            return format!("{}/backend-api/wham/usage", path.get(..index).unwrap_or_default());
        }
    }
    if path.is_empty() && matches!(host, "chatgpt.com" | "chat.openai.com") {
        return "/backend-api/wham/usage".into();
    }
    format!("{path}/api/codex/usage")
}
