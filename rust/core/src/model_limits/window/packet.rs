//! Plain metadata admission. No object identities or caller data survive a call.
//! Non-representable inputs stay on the ordered host path.
use super::{capacity, catalog_window, positive};
use crate::model_limits::default_output;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Entry<'a> {
    id: &'a str,
    name: Option<&'a str>,
    context_window: Option<u64>,
    default_context_window: Option<u64>,
    max_context_window: Option<u64>,
    max_tokens: Option<u64>,
    default_max_tokens: Option<u64>,
    standard_price_input_tokens: Option<u64>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ResultInfo<'a> {
    provider: &'a str,
    id: &'a str,
    name: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    max_output_tokens: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    context: Option<Context>,
    #[serde(skip_serializing_if = "Option::is_none")]
    default_max_tokens: Option<u64>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Context {
    context_window: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    default_context_window: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    max_context_window: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    standard_price_input_tokens: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pricing_warning: Option<String>,
}

fn number(v: Option<u64>) -> f64 {
    v.and_then(|n| Value::from(n).as_f64()).unwrap_or(f64::NAN)
}

type Catalog<'a> = (&'a str, &'a str, Vec<Entry<'a>>, Vec<Option<u64>>);

fn resolved(input: &str) -> Option<String> {
    let (provider, id, models, defaults): Catalog<'_> = serde_json::from_str(input).ok()?;
    let found = models.into_iter().find(|e| e.id == id);
    let configured = found.is_some();
    let item = found.unwrap_or_default();
    let tokens = defaults.first().copied().flatten();
    let fallback = defaults.get(1).copied().flatten();
    let maximum = item.max_context_window;
    let exact = item.context_window;
    let soft = item.default_context_window;
    let standard = item.standard_price_input_tokens;
    let row = [
        None,
        fallback,
        maximum,
        exact.or(soft),
        item.max_tokens.or(configured.then_some(0)),
        item.default_max_tokens.or(Some(0)),
        soft,
        maximum,
        standard,
        exact,
        item.max_tokens,
        tokens,
    ];
    let plan = catalog_window(&row.map(number));
    if let Some((kind, message)) = super::window_error(plan) {
        return Some(json!({"raise":kind,"args":[message]}).to_string());
    }
    let slot = |shift: u32| {
        usize::try_from((plan >> shift) & 15)
            .ok()
            .and_then(|i| row.get(i).copied().flatten())
    };
    let context = slot(4).map(|context_window| Context {
        context_window,
        default_context_window: slot(8),
        max_context_window: maximum,
        standard_price_input_tokens: standard,
        pricing_warning: (plan & 8192 != 0).then(|| "extended-context-may-cost-more".into()),
    });
    let output = item.default_max_tokens.or(match plan >> 14 {
        1 => item.max_tokens,
        2 => tokens,
        _ => None,
    });
    let info = ResultInfo {
        provider,
        id,
        name: item.name.unwrap_or(id),
        max_output_tokens: item.max_tokens,
        context,
        default_max_tokens: output,
    };
    serde_json::to_string(&(info, false)).ok()
}

fn valid_context(ctx: &Context) -> bool {
    let window = ctx.context_window;
    let soft = ctx.default_context_window;
    let max = ctx.max_context_window;
    [Some(window), soft, max, ctx.standard_price_input_tokens]
        .into_iter()
        .flatten()
        .all(|n| positive(number(Some(n))))
        && max.is_none_or(|n| window <= n && soft.is_none_or(|s| s <= n))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Options {
    max_bytes: usize,
    #[serde(default)]
    defaults: serde_json::Map<String, Value>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Info<'a> {
    provider: &'a str,
    id: &'a str,
    name: &'a str,
    max_output_tokens: Option<u64>,
    default_max_tokens: Option<u64>,
    context: Option<Context>,
}

fn normalize(input: &str) -> Option<String> {
    // Preserve own key order even when a caller has edited the metadata.
    let (provider, id, raw, options): (&str, &str, &serde_json::value::RawValue, Options) =
        serde_json::from_str(input).ok()?;
    if !options.defaults.is_empty() {
        return None;
    }
    normalized(provider, id, raw.get(), options.max_bytes)
}

fn normalized(provider: &str, id: &str, raw: &str, max_bytes: usize) -> Option<String> {
    let info: Info<'_> = serde_json::from_str(raw).ok()?;
    if provider != info.provider
        || id != info.id
        || info.name.is_empty()
        || !info.context.as_ref().is_none_or(valid_context)
    {
        return None;
    }
    let window = info.context.as_ref().map(|ctx| ctx.context_window);
    let max = info.context.as_ref().and_then(|ctx| ctx.max_context_window);
    let result = capacity(
        number(window),
        number(max),
        number(info.default_max_tokens),
        number(info.max_output_tokens),
    );
    if let Some(reason) = result.reason() {
        let message = format!("route \"{provider}\" resolved model \"{id}\" with {reason}");
        return Some(json!({"raise":"ModelError","args":[message,"INVALID_MODEL_INFO"]}).to_string());
    }
    let prefix = raw.strip_suffix('}')?;
    let context = if window.is_some() {
        ""
    } else {
        r#","context":{"contextWindow":200000}"#
    };
    let out = format!(r#"{prefix}{context},"inputModalities":["text","image","document"]}}"#);
    (out.len() <= max_bytes).then(|| format!("[{out},true]"))
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Config<'a> {
    provider: &'a str,
    model: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    max_tokens: Option<u64>,
}

fn call(input: &str) -> Option<String> {
    let (config, info, defaults): (Config<'_>, Value, Value) = serde_json::from_str(input).ok()?;
    let config = apply_defaults(config, &info, &defaults)?;
    Some(json!([{"config":config},false,[["context",1,"context"],["inputModalities",1,"inputModalities"]]]).to_string())
}

fn apply_defaults<'a>(mut config: Config<'a>, info: &Value, defaults: &Value) -> Option<Config<'a>> {
    if config.max_tokens.is_some() || !info.get("inputModalities")?.is_array() || !defaults.is_object() {
        return None;
    }
    let context = Context::deserialize(info.get("context")?).ok()?;
    if !valid_context(&context) {
        return None;
    }
    if let Some(v) = info.get("defaultMaxTokens").or_else(|| defaults.get("maxTokens")) {
        let ceiling = match info.get("maxOutputTokens") {
            Some(n) => n.as_u64()?,
            None => u64::MAX,
        };
        let n = v.as_u64()?.min(ceiling);
        if default_output(number(Some(n)), f64::INFINITY, number(Some(context.context_window))).is_finite() {
            config.max_tokens = Some(n);
        }
    }
    Some(config)
}

/// Resolve a catalog or call packet, returning an empty result for a live host projection.
#[must_use]
pub fn packet(operation: &str, input: &str) -> String {
    match operation {
        "dispatch" => dispatch(input),
        "resolved" => resolved(input),
        "normalize" => normalize(input),
        "call" => call(input),
        _ => None,
    }
    .unwrap_or_default()
}

// The live host keeps the message list and all capabilities. Only caller
// scalars and the adapter's detached model metadata enter the window.
fn dispatch(input: &str) -> Option<String> {
    let (provider, model, info, limit, defaults, options, slots): (
        &str,
        &str,
        &serde_json::value::RawValue,
        usize,
        Value,
        Value,
        Option<Vec<bool>>,
    ) = serde_json::from_str(input).ok()?;
    if !defaults.as_object()?.is_empty() || options.get("provider")? != provider || options.get("model")? != model {
        return None;
    }
    let result = normalized(provider, model, info.get(), limit)?;
    let normalized: Value = serde_json::from_str(&result).ok()?;
    let info = normalized.get(0)?;
    let config = Config::deserialize(&options).ok()?;
    let config = serde_json::to_value(apply_defaults(config, info, &defaults)?).ok()?;
    let replay = slots.is_none_or(|states| states.contains(&true));
    Some(
        json!({
            "config":config, "merge":config != options, "model":info,
            "projection":{"input":false, "tools":false, "replay":replay}
        })
        .to_string(),
    )
}
