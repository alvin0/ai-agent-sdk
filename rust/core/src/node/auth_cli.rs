mod render;
mod usage;

use super::field;
use crate::io::{
    AbortSignal, Host, Value,
    bridge::{PolicyResult, callback_error, policy_fault},
};
use serde_json::{Map, json};

const HELP: &str = concat!(
    "Usage: ai-agent-sdk-antigravity-login [--browser] [--status | --models] [--force] [--no-open]\n",
    "       [--account NAME | --path FILE] [--project PROJECT_ID]\n",
    "Google OAuth sign-in uses localhost:51121/oauth-callback. Forward port 51121 when using SSH.\n",
    "Set AI_AGENT_SDK_ANTIGRAVITY_CLIENT_ID and, if required, AI_AGENT_SDK_ANTIGRAVITY_CLIENT_SECRET.\n",
);

fn text<'a>(input: &'a Value, key: &str) -> &'a str {
    field(input, key).as_str().unwrap_or_default()
}

fn toggle(provider: &str, flag: &str) -> Option<&'static str> {
    match flag {
        "--force" => Some("force"),
        "--status" => Some("status"),
        "--browser" if provider == "codex" => Some("browser"),
        "--usage" if provider == "codex" => Some("usage"),
        "--models" if provider != "codex" => Some("models"),
        "--no-open" if provider == "antigravity" => Some("noOpen"),
        "--help" | "-h" if provider == "antigravity" => Some("help"),
        _ => None,
    }
}

fn option(provider: &str, flag: &str) -> Option<&'static str> {
    match flag {
        "--path" => Some("path"),
        "--account" => Some("account"),
        "--port" if provider == "codex" => Some("port"),
        "--issuer" if provider != "antigravity" => Some("issuer"),
        "--github-api" if provider == "copilot" => Some("githubApi"),
        "--project" if provider == "antigravity" => Some("projectId"),
        _ => None,
    }
}

fn port(value: &str) -> PolicyResult {
    let text = value.trim();
    let base = [("0x", 16), ("0X", 16), ("0b", 2), ("0B", 2), ("0o", 8), ("0O", 8)]
        .into_iter()
        .find_map(|(prefix, base)| text.strip_prefix(prefix).map(|digits| (digits, base)));
    let port = if let Some((text, base)) = base {
        u32::from_str_radix(text, base).ok().map(f64::from)
    } else {
        text.parse::<f64>().ok()
    };
    let port = port
        .filter(|value| value.fract() == 0.0 && (1.0..=65535.0).contains(value))
        .ok_or_else(|| policy_fault("Error", format!("invalid --port \"{value}\"")))?;
    Ok(json!(port))
}

fn store_flag(flags: &mut Map<String, Value>, provider: &str, key: &str, value: &str) -> Result<(), Value> {
    if key == "port" {
        flags.insert(key.into(), port(value)?);
    } else if key == "account" && provider != "antigravity" {
        let value = super::auth::policy(
            "account",
            &json!({ "name": value, "provider": provider }),
            &mut |_, _| Ok(Value::Null),
        )?;
        flags.insert("path".into(), value);
    } else {
        flags.insert(key.into(), json!(value));
    }
    Ok(())
}

fn parse(input: &Value) -> PolicyResult {
    let provider = text(input, "provider");
    let google = provider == "antigravity";
    let mut args = field(input, "args")
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str);
    let mut flags = Map::new();
    while let Some(arg) = args.next() {
        if let Some(key) = toggle(provider, arg) {
            flags.insert(key.into(), Value::Bool(true));
        } else if let Some(key) = option(provider, arg) {
            let value = args
                .next()
                .filter(|value| !value.is_empty() && !value.starts_with(if google { "-" } else { "--" }));
            let value = value.ok_or_else(|| {
                policy_fault(
                    "Error",
                    format!("{arg} {} a value", if google { "needs" } else { "requires" }),
                )
            })?;
            store_flag(&mut flags, provider, key, value)?;
        } else if google && arg != "--browser" {
            return Err(policy_fault("Error", format!("Unknown flag {arg}")));
        } else if !google && arg.starts_with('-') {
            return Err(policy_fault("Error", format!("unknown flag \"{arg}\"")));
        }
    }
    if google && flags.contains_key("path") && flags.contains_key("account") {
        return Err(policy_fault("Error", "Choose either --path or --account"));
    }
    if google && flags.contains_key("status") && flags.contains_key("models") {
        return Err(policy_fault("Error", "Choose either --status or --models"));
    }
    Ok(Value::Object(flags))
}

pub fn policy(operation: &str, input: &Value) -> PolicyResult {
    match operation {
        "flags" => parse(input),
        "help" => Ok(json!(HELP)),
        "span" => Ok(json!(usage::span(field(input, "seconds").as_f64().unwrap_or_default()))),
        "usage" => Ok(json!(usage::render(field(input, "usage"), text(input, "location")))),
        "failure" => Ok(json!(render::failure(input))),
        "prompt" => Ok(json!(render::prompt(input))),
        "poll" => Ok(render::poll(input)),
        _ => Err(policy_fault("Error", format!("Unknown auth CLI policy: {operation}"))),
    }
}

async fn call(host: &impl Host, name: &str, payload: Value, signal: &AbortSignal) -> PolicyResult {
    host.call(name, payload, signal).await.map_err(callback_error)
}

async fn print(host: &impl Host, message: String, signal: &AbortSignal) -> Result<(), Value> {
    call(host, "node.cli.print", json!(message), signal).await.map(|_| ())
}

async fn status(host: &impl Host, provider: &str, record: &Value, signal: &AbortSignal) -> PolicyResult {
    let signed_in = field(record, "signedIn") == true;
    let now = host.now_ms();
    print(host, render::status(provider, record, now), signal).await?;
    if !signed_in {
        return Ok(json!(1));
    }
    if provider == "copilot" {
        let result = call(host, "node.cli.exchange", Value::Null, signal).await?;
        print(host, render::exchange(&result, host.now_ms()), signal).await?;
        return Ok(json!(u32::from(field(&result, "ok") != true)));
    }
    Ok(json!(0))
}

async fn models(host: &impl Host, provider: &str, signal: &AbortSignal) -> PolicyResult {
    let value = call(host, "node.cli.models", Value::Null, signal).await?;
    let (text, code) = render::models(provider, &value);
    print(host, text, signal).await?;
    Ok(json!(code))
}

pub async fn run(host: &impl Host, input: &Value, signal: &AbortSignal) -> PolicyResult {
    let provider = text(input, "provider");
    let flags = field(input, "flags");
    if field(flags, "help") == true {
        print(host, HELP.into(), signal).await?;
        return Ok(json!(0));
    }
    let location = call(host, "node.cli.configure", flags.clone(), signal).await?;
    if provider == "antigravity" && field(flags, "models") == true {
        return models(host, provider, signal).await;
    }
    let force = field(flags, "force") == true;
    let record = read_for_run(host, (provider, flags), &location, signal).await?;
    if let Some(code) = report(host, input, &record, signal).await? {
        return Ok(code);
    }
    let revision = if provider == "antigravity" && force {
        call(host, "node.cli.revision", Value::Null, signal).await?
    } else {
        Value::Null
    };
    let result = call(
        host,
        "node.cli.login",
        json!({
            "revision": revision, "browser": provider == "antigravity" || field(flags, "browser") == true,
        }),
        signal,
    )
    .await?;
    print(host, render::signed_in(provider, &result, &location), signal).await?;
    Ok(json!(0))
}

async fn read_for_run(
    host: &impl Host,
    (provider, flags): (&str, &Value),
    location: &Value,
    signal: &AbortSignal,
) -> PolicyResult {
    if provider == "antigravity" && field(flags, "force") == true && field(flags, "status") != true {
        Ok(json!({ "location": location }))
    } else {
        call(host, "node.cli.read", location.clone(), signal).await
    }
}

fn action(input: &Value, record: &Value) -> &'static str {
    let flags = field(input, "flags");
    let signed_in = field(record, "signedIn") == true;
    if field(flags, "status") == true || (field(flags, "usage") == true && !signed_in) {
        "status"
    } else if field(flags, "models") == true {
        "models"
    } else if field(flags, "usage") == true {
        "usage"
    } else if field(flags, "force") != true && signed_in && field(record, "stale") != true {
        if field(input, "provider") == "antigravity" {
            "status"
        } else {
            "existing"
        }
    } else {
        "login"
    }
}

async fn report(host: &impl Host, input: &Value, record: &Value, signal: &AbortSignal) -> Result<Option<Value>, Value> {
    let provider = text(input, "provider");
    let result = match action(input, record) {
        "status" => status(host, provider, record, signal).await?,
        "models" => models(host, provider, signal).await?,
        "usage" => {
            let usage = call(host, "node.cli.usage", Value::Null, signal).await?;
            print(host, usage::render(&usage, text(record, "location")), signal).await?;
            json!(0)
        }
        "existing" => {
            print(host, render::existing(provider, record), signal).await?;
            json!(0)
        }
        _ => return Ok(None),
    };
    Ok(Some(result))
}
