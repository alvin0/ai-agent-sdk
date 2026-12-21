use super::{field, text};
use serde_json::{Value, json};

pub const GRAY: &str = "\x1b[90m";
pub const BOLD: &str = "\x1b[1m";
pub const RESET: &str = "\x1b[0m";
const BLUE: &str = "\x1b[94m";

pub(super) fn value(input: &Value, key: &str, fallback: &str) -> String {
    let value = field(input, key);
    if value.is_null() {
        return fallback.to_owned();
    }
    value.as_str().map_or_else(|| value.to_string(), str::to_owned)
}

pub(super) fn failure(input: &Value) -> String {
    let message = text(input, "message");
    match text(input, "provider") {
        "codex" => {
            let what = if field(input, "usage") == true {
                "usage request"
            } else {
                "login"
            };
            format!("\ncodex: {what} failed — {message}\n")
        }
        "copilot" => format!("\ncopilot: {message}\n"),
        _ => format!("{message}\n"),
    }
}

pub(super) fn prompt(input: &Value) -> String {
    let provider = text(input, "provider");
    let url = text(input, "url");
    if provider == "antigravity" {
        return format!("Open this URL to sign in with Google:\n{url}\n");
    }
    if field(input, "browser") == true {
        return format!(
            concat!(
                "\n{bold}Sign in to Codex{reset} {gray}(browser){reset}\n",
                "\n  Opening your browser. If it does not open, visit:\n     {blue}{url}{reset}\n",
                "\n{gray}  waiting for the browser to return to localhost… (Ctrl-C to cancel){reset}\n"
            ),
            bold = BOLD,
            reset = RESET,
            gray = GRAY,
            blue = BLUE,
            url = url
        );
    }
    let code = text(input, "code");
    let (name, minutes) = if provider == "codex" {
        ("Codex", 15.0)
    } else {
        (
            "GitHub Copilot",
            (field(input, "expires").as_f64().unwrap_or_default() / 60.0).round(),
        )
    };
    let warning = value(
        input,
        "warning",
        "Only continue if YOU started this login. If someone sent you this code, stop.",
    );
    format!(
        concat!(
            "\n{bold}Sign in to {name}{reset} {gray}(device authorization){reset}\n",
            "\n  1. Open this URL and sign in:\n     {blue}{url}{reset}\n",
            "\n  2. Enter this one-time code {gray}(expires in {minutes} minutes){reset}:\n",
            "     {bold}{blue}{code}{reset}\n\n{gray}{warning}{reset}\n\n"
        ),
        bold = BOLD,
        gray = GRAY,
        blue = BLUE,
        reset = RESET,
        name = name,
        url = url,
        minutes = minutes,
        code = code,
        warning = warning
    )
}

pub(super) fn poll(input: &Value) -> Value {
    let elapsed = field(input, "elapsed").as_f64().unwrap_or_default();
    let last = field(input, "last").as_f64().unwrap_or_default();
    if elapsed != 0.0 && elapsed - last < 15000.0 {
        return Value::Null;
    }
    let seconds = (elapsed / 1000.0 + 0.5).floor();
    let interval = if text(input, "provider") == "copilot" {
        format!(" (polling every {}s)", field(input, "interval"))
    } else {
        String::new()
    };
    json!({ "last": elapsed, "message": format!("{GRAY}  waiting for approval… {seconds}s{interval}{RESET}\n") })
}

pub(super) fn existing(provider: &str, record: &Value) -> String {
    let account = value(record, "identity", "this account");
    let location = text(record, "location");
    let extra = if provider == "copilot" {
        ", or --status to verify"
    } else {
        ""
    };
    format!(
        "{provider}: already signed in as {account}\n{GRAY}  {location}\n{hint}{RESET}\n",
        hint = format_args!("  pass --force to sign in again{extra}"),
    )
}

pub(super) fn status(provider: &str, record: &Value, now: f64) -> String {
    let signed_in = field(record, "signedIn") == true;
    let location = text(record, "location");
    if provider == "antigravity" {
        if !signed_in {
            return format!("Not signed in. Credentials: {location}\n");
        }
        let project = text(record, "projectId");
        let email = field(record, "email")
            .as_str()
            .map_or_else(String::new, |email| format!("Account: {email}\n"));
        let expiry = if field(record, "expires").as_f64().unwrap_or_default() > now {
            "valid"
        } else {
            "expired (refreshes when used)"
        };
        return format!(
            "Signed in to Antigravity. Project: {project}\nCredentials: {location}\n{email}Access token {expiry}.\n"
        );
    }
    if !signed_in {
        return format!("{provider}: not signed in {GRAY}({location}){RESET}\n");
    }
    let details = if provider == "codex" {
        let status = if field(record, "stale") == true {
            "needs refresh"
        } else {
            "valid"
        };
        format!(
            "  account : {}\n  email   : {}\n  plan    : {}\n  token   : {status}\n",
            value(record, "accountId", "<none>"),
            value(record, "email", "<undisclosed>"),
            value(record, "planType", "<undisclosed>")
        )
    } else {
        format!(
            "  login    : {}\n  account  : {}\n  scope    : {}\n  stored   : {location} {GRAY}(git-ignored){RESET}\n",
            value(record, "login", "<undisclosed>"),
            value(record, "accountId", "<undisclosed>"),
            value(record, "scope", "<undisclosed>")
        )
    };
    format!("{provider}: signed in {GRAY}({location}){RESET}\n{details}")
}

pub(super) fn signed_in(provider: &str, result: &Value, location: &Value) -> String {
    if provider == "antigravity" {
        let location = location.as_str().unwrap_or_default();
        return format!("Signed in to Antigravity. Credentials saved to {location}\n");
    }
    let details = if provider == "codex" {
        format!(
            "  account : {}\n  email   : {}\n  plan    : {}\n  stored  : ",
            value(result, "accountId", "<none>"),
            value(result, "email", "<undisclosed>"),
            value(result, "planType", "<undisclosed>")
        )
    } else {
        format!(
            "  login    : {}\n  account  : {}\n  scope    : {}\n  stored   : ",
            value(result, "login", "<undisclosed>"),
            value(result, "accountId", "<undisclosed>"),
            value(result, "scope", "<undisclosed>")
        )
    };
    let path = text(result, "location");
    format!("\n{BOLD}{provider}: signed in{RESET}\n{details}{path} {GRAY}(git-ignored){RESET}\n")
}

pub(super) fn exchange(result: &Value, now: f64) -> String {
    if field(result, "ok") != true {
        return format!("  exchange : failed — {}\n", text(result, "message"));
    }
    let expires = field(result, "expiresAtMs").as_f64().unwrap_or_default();
    let seconds = ((expires - now) / 1000.0 + 0.5).floor().max(0.0);
    let endpoint = value(result, "declaredApiEndpoint", "<undisclosed>");
    format!(
        concat!(
            "  exchange : ok {gray}(api token valid for ~{seconds}s){reset}\n",
            "  declared : {endpoint} {gray}(diagnostic only; never used as a base URL){reset}\n"
        ),
        gray = GRAY,
        reset = RESET,
        seconds = seconds,
        endpoint = endpoint
    )
}

fn lines<'a>(value: &'a Value, key: &str) -> impl Iterator<Item = &'a Value> {
    field(value, key).as_array().into_iter().flatten()
}

pub(super) fn models(provider: &str, result: &Value) -> (String, u32) {
    use std::fmt::Write;
    let mut output = String::new();
    if provider == "antigravity" {
        for model in result.as_array().into_iter().flatten() {
            let _ = writeln!(output, "{}\t{}", text(model, "id"), text(model, "name"));
        }
        return (output, 0);
    }
    let base = text(result, "base");
    let _ = writeln!(
        output,
        "\n{BOLD}copilot: generation models{RESET} {GRAY}({base}/models){RESET}"
    );
    for row in lines(result, "generation") {
        let (model, endpoint, source, protocol) = (
            text(row, "model"),
            text(row, "endpoint"),
            text(row, "source"),
            text(row, "protocolId"),
        );
        let _ = writeln!(output, "  {model:34} {endpoint:17} {GRAY}{source} · {protocol}{RESET}");
    }
    if lines(result, "embedding").next().is_some() {
        let _ = writeln!(output, "\n{BOLD}copilot: embedding models{RESET}");
        for row in lines(result, "embedding") {
            let _ = writeln!(output, "  {}", text(row, "id"));
        }
    }
    if lines(result, "omitted").next().is_some() {
        let _ = writeln!(output, "\n{GRAY}omitted entries (advisory):{RESET}");
        for row in lines(result, "omitted") {
            let id = text(row, "id");
            let id = if id.is_empty() { "<no id>" } else { id };
            let _ = writeln!(output, "  {GRAY}{id} — {}{RESET}", text(row, "reason"));
        }
    }
    output.push('\n');
    let empty = field(result, "empty") == true;
    (output, u32::from(empty))
}
