use super::{
    field,
    render::{BOLD, GRAY, RESET},
    text,
};
use serde_json::Value;

const RED: &str = "\x1b[91m";

pub(super) fn span(seconds: f64) -> String {
    let total = (seconds + 0.5).floor().max(0.0);
    let days = (total / 86400.0).floor();
    let hours = (total % 86400.0 / 3600.0).floor();
    let minutes = (total % 3600.0 / 60.0).floor();
    if days > 0.0 {
        return if hours > 0.0 {
            format!("{days}d {hours}h")
        } else {
            format!("{days}d")
        };
    }
    if hours > 0.0 {
        return if minutes > 0.0 {
            format!("{hours}h {minutes}m")
        } else {
            format!("{hours}h")
        };
    }
    format!("{}m", minutes.max(if total > 0.0 { 1.0 } else { 0.0 }))
}

fn window(window: &Value, fallback: &str) -> Option<String> {
    if window.is_null() {
        return None;
    }
    let label = field(window, "windowSeconds")
        .as_f64()
        .map_or_else(|| fallback.to_owned(), |seconds| format!("{} window", span(seconds)));
    let reset = if let Some(seconds) = field(window, "resetAfterSeconds").as_f64() {
        format!("resets in {}", span(seconds))
    } else if let Some(time) = field(window, "resetsAt").as_str() {
        format!("resets at {time}")
    } else {
        "reset time unknown".into()
    };
    let remaining = field(window, "remainingPercent");
    let used = field(window, "usedPercent");
    let tone = if remaining.as_f64().unwrap_or_default() <= 0.0 {
        RED
    } else {
        BOLD
    };
    Some(format!(
        "  {label:12}: {tone}{remaining}% left{RESET} {GRAY}({used}% used, {reset}){RESET}"
    ))
}

fn credits(usage: &Value) -> Option<String> {
    let input = field(usage, "credits");
    if input.is_null() {
        return None;
    }
    let value = if field(input, "unlimited") == true {
        "unlimited".into()
    } else if field(input, "hasCredits") != true {
        "none".into()
    } else {
        super::render::value(input, "balance", "available")
    };
    Some(format!("  credits     : {value}"))
}

pub(super) fn render(usage: &Value, location: &str) -> String {
    use std::fmt::Write;
    let plan = field(usage, "planType")
        .as_str()
        .map_or_else(String::new, |plan| format!(" (plan {plan})"));
    let mut output = format!("codex: usage{plan} {GRAY}({location}){RESET}\n");
    let limit = field(usage, "rateLimit");
    for line in [
        window(field(limit, "primary"), "primary"),
        window(field(limit, "secondary"), "secondary"),
    ]
    .into_iter()
    .flatten()
    {
        let _ = writeln!(output, "{line}");
    }
    if field(limit, "limitReached") == true || usage.get("limitReachedType").is_some() {
        let detail = usage
            .get("limitReachedType")
            .map_or_else(String::new, |kind| format!(": {}", kind.as_str().unwrap_or_default()));
        let _ = writeln!(output, "  {RED}limit reached{detail}{RESET}");
    }
    if let Some(line) = credits(usage) {
        let _ = writeln!(output, "{line}");
    }
    for (slug, item) in field(usage, "models").as_object().into_iter().flatten() {
        let state = if field(item, "available") == false {
            let when = item
                .get("availableAt")
                .map_or_else(String::new, |_| format!(" until {}", text(item, "availableAt")));
            format!("{RED}unavailable{RESET}{when}")
        } else {
            "available".into()
        };
        let _ = writeln!(output, "  model       : {slug} {state}");
    }
    output
}
