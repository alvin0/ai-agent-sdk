//! Apply the same plan as the JS loader to explicit settings files.
use super::{HookDiagnostic, Shell, failure};
use crate::run_engine::agent::{Error, Hook, HookEvent, HookFailurePolicy};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{collections::BTreeMap, time::Duration};

/// Process-local effects needed while reading the files. No implicit files are read.
pub trait Files {
    /// Report a load diagnostic when encountered. Defaults to collecting it only in the return value.
    fn diagnostic(&self, _item: &HookDiagnostic) {}
    /// Resolve a path in the selected project.
    fn resolve(&self, path: &str) -> String;
    /// Read one settings file. None indicates a read failure.
    fn read(&self, path: &str) -> Option<String>;
    /// Validate a regular expression and return its display name for deduplication.
    fn matcher(&self, source: &str) -> Result<String, String>;
    /// Return a normalized URL with the fragment removed and the protocol including its colon.
    fn url(&self, value: &str) -> Result<(String, String), String>;
    /// Normalize and validate explicit header names and values.
    fn headers(&self, values: BTreeMap<String, String>) -> Result<BTreeMap<String, String>, String>;
}

/// Transport for a registration admitted by the shared settings policy.
#[derive(Deserialize)]
#[serde(untagged)]
pub enum Transport {
    /// Launch a subprocess.
    Command {
        /// Executable name or script.
        command: String,
        /// Direct arguments when no interpreter was selected.
        #[serde(default)]
        args: Vec<String>,
        /// Interpreter for scripts. None for direct execution.
        #[serde(default, deserialize_with = "shell")]
        shell: Option<Shell>,
    },
    /// POST a request without following redirects.
    Http {
        /// Resolved HTTP or HTTPS URL.
        url: String,
        /// Header templates.
        headers: BTreeMap<String, String>,
        /// Names explicitly allowed to expand.
        #[serde(rename = "allowedEnvVars")]
        allowed: Vec<String>,
    },
}

fn shell<'de, D: serde::Deserializer<'de>>(decoder: D) -> Result<Option<Shell>, D::Error> {
    match Value::deserialize(decoder)? {
        Value::Bool(true) => Ok(Some(Shell::Platform)),
        Value::String(value) if value == "bash" => Ok(Some(Shell::Bash)),
        Value::String(value) if value == "powershell" => Ok(Some(Shell::PowerShell)),
        _ => Err(serde::de::Error::custom("Invalid command shell")),
    }
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Matcher {
    Names(String),
    Pattern { pattern: String, display: String },
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Common {
    matcher: Matcher,
    timeout_ms: f64,
    on_failure: HookFailurePolicy,
    #[serde(rename = "async")]
    background: bool,
}

/// One effective registration in file order.
#[derive(Deserialize)]
pub struct Entry {
    /// Resolved file that contributed this registration.
    pub file: String,
    /// Event at which to launch the handler.
    pub event: HookEvent,
    common: Common,
    /// Transport selected by the file.
    pub transport: Transport,
}

impl Entry {
    /// Convert an entry to the corresponding registry slot.
    pub fn registration(&self) -> Result<(Hook, Duration, &str), Error> {
        let timeout = Duration::try_from_secs_f64(self.common.timeout_ms / 1000.0)
            .map_err(|error| Error::config(error.to_string()))?;
        let hook = Hook::new(self.event)
            .background(self.common.background)
            .timeout(timeout)
            .on_failure(self.common.on_failure);
        Ok(match &self.common.matcher {
            Matcher::Pattern { pattern, display } => (hook.regex(pattern), timeout, display),
            Matcher::Names(names) => (hook.matcher(names), timeout, names),
        })
    }
}

/// Parse, validate and deduplicate the named files. Diagnostics retain their event and file.
pub fn load(
    project: &str,
    paths: &[String],
    windows: bool,
    source: &impl Files,
) -> Result<(Vec<Entry>, Vec<HookDiagnostic>), Error> {
    let input = json!({"projectDir":project,"files":paths,"windows":windows,
        "events":HookEvent::all()});
    let mut reports = Vec::new();
    let rows = super::super::settings::plan(&input, &mut |kind, value| effect(kind, value, source, &mut reports))
        .map_err(failure)?;
    let entries = serde_json::from_value(rows).map_err(|err| Error::config(err.to_string()))?;
    Ok((entries, reports))
}

fn effect(kind: &str, value: Value, source: &impl Files, reports: &mut Vec<HookDiagnostic>) -> Result<Value, Value> {
    let text = value.as_str().unwrap_or_default();
    let failed = || json!({"message":format!("Could not read hook settings from {text}")});
    match kind {
        "read" => source.read(text).map(Value::String).ok_or_else(failed),
        "malformed" => Err(failed()),
        "resolve" => Ok(json!(
            source.resolve(value.get(1).and_then(Value::as_str).unwrap_or_default())
        )),
        "diagnostic" => {
            if let Ok(warning) = serde_json::from_value(value) {
                source.diagnostic(&warning);
                reports.push(warning);
            }
            Ok(Value::Null)
        }
        "matcher" => Ok(match source.matcher(text) {
            Ok(name) => json!({"value":{"pattern":text, "display":name},"identity":name}),
            Err(error) => json!({"error":error}),
        }),
        "url" => Ok(match source.url(text) {
            Ok((href, protocol)) => json!({"href":href,"protocol":protocol}),
            Err(error) => json!({"error":error}),
        }),
        "headers" => {
            let mut headers: BTreeMap<String, String> =
                serde_json::from_value(value).map_err(|err| json!({"message":err.to_string()}))?;
            headers.retain(|name, _| !name.eq_ignore_ascii_case("content-type"));
            Ok(match source.headers(headers) {
                Ok(headers) => json!({"headers":headers}),
                Err(error) => json!({"error":error}),
            })
        }
        _ => Err(json!({"message":"unhandled settings effect"})),
    }
}
