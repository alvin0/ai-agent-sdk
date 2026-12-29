//! A pull acknowledges the whole publication, including its final event.
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Pull {
    inline: bool,
    sink: bool,
    reading: bool,
    events: Vec<String>,
    exit: Option<String>,
    #[serde(default)]
    hook_aborted: bool,
    admission: bool,
}

impl Pull {
    pub(super) fn plan(mut self) -> Value {
        let (handoff, project) = if self.inline {
            crate::run_engine::session_stream::handoff::Grant::receipt(&self.events, &mut self.reading)
        } else {
            let handoff = match self.events.last().map(String::as_str) {
                Some("step-start") => json!(1),
                Some("text-delta") => json!(4),
                _ => Value::Bool(true),
            };
            (handoff, Vec::new())
        };
        let exit = self.exit.as_deref();
        let fault = match exit {
            Some("aborted") if self.hook_aborted => Some("aborted"),
            Some("close" | "error" | "aborted") | None => None,
            Some("rethrow" | "reject" | "typeError" | "rangeError" | "stopped") => exit,
            Some(_) => Some("Unknown turn exit"),
        };
        json!({
            "reading": self.reading, "handoff": handoff, "project": project,
            "finished": self.admission || exit.is_some(), "reject": exit == Some("reject"),
            "finish": exit.is_some(), "publishEnd": !self.sink && exit.is_some(),
            "failed": self.sink && exit == Some("error"), "fault": fault,
            "reason": if exit == Some("error") { "error" } else { "close" }
        })
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Stop {
    inline: bool,
    timeout: Option<f64>,
    finished: bool,
    started: bool,
    failed: bool,
    aborted: bool,
}

impl Stop {
    pub(super) fn plan(self) -> Value {
        let kind = if self.inline { "agent" } else { "turn" };
        let timeout = self.timeout.unwrap_or(30_000.);
        let message = format!("{kind} producer ignored cancellation for more than {timeout}ms");
        json!({
            "abort": self.started || self.finished,
            "interrupt": self.started && !self.finished,
            "error": self.failed && !self.aborted,
            "stopped": format!("{kind} event consumer stopped"),
            "timeout": timeout,
            "message": message,
            "code": format!("{}_TEARDOWN_TIMEOUT",kind.to_uppercase())
        })
    }
}
