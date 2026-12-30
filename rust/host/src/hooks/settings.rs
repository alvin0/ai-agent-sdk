//! Explicit settings file effects.
use super::{CommandHook, HookDiagnostic, HttpHook};
use crate::{
    Error, Hook, HookEvent, HookInput, HookOutput, SessionBuilder,
    core::node::hooks::native::{
        Headers,
        settings::{self, Entry, Files, Transport},
    },
};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::Arc,
};

enum Handler {
    Command(CommandHook),
    Http(HttpHook),
}

/// One loaded hook, preserving the file's event and matcher.
pub struct HookRegistration {
    event: HookEvent,
    matcher: String,
    policy: Hook,
    handler: Handler,
}

impl HookRegistration {
    /// Lifecycle point selected by the file.
    pub fn event(&self) -> HookEvent {
        self.event
    }
    /// Normalized matcher. Defaults to all subjects.
    pub fn matcher(&self) -> &str {
        &self.matcher
    }
    /// True when the session collects the result asynchronously. Defaults to false.
    pub fn is_background(&self) -> bool {
        self.policy.is_background()
    }
    /// Invoke only this handler. Session attachment additionally enforces registration policy.
    pub async fn run(&self, input: HookInput) -> Result<HookOutput, Error> {
        match &self.handler {
            Handler::Command(command) => command.run(input).await,
            Handler::Http(http) => http.run(input).await,
        }
    }

    fn attach(self, session: SessionBuilder) -> SessionBuilder {
        let policy = self.policy.clone();
        let shared = std::sync::Arc::new(self);
        session.lifecycle_hook(policy, move |input| {
            let registration = shared.clone();
            async move { registration.run(input).await }
        })
    }

    fn build(project: &Project, row: Entry) -> Result<Self, Error> {
        let root = &project.0;
        let (policy, deadline, matcher) = row.registration()?;
        let matcher = matcher.to_owned();
        let handler = match row.transport {
            Transport::Command { command, args, shell } => {
                let hook = CommandHook::new(command).project_dir(root).timeout(deadline);
                Handler::Command(if let Some(shell) = shell {
                    hook.shell(shell)
                } else {
                    hook.args(args)
                })
            }
            Transport::Http { url, headers, allowed } => {
                let mut hook = HttpHook::new(url)?.project_dir(root).timeout(deadline);
                hook.headers = Headers {
                    values: headers,
                    allow: allowed,
                    expand: true,
                };
                Handler::Http(hook)
            }
        };
        let handler = if let Some(report) = project.1.clone() {
            let event = row.event;
            let listener = move |mut item: HookDiagnostic| {
                item.file = Some(row.file.clone());
                item.event = Some(event.name().into());
                report(item)
            };
            match handler {
                Handler::Command(cmd) => Handler::Command(cmd.on_diagnostic(listener)),
                Handler::Http(http) => Handler::Http(http.on_diagnostic(listener)),
            }
        } else {
            handler
        };
        Ok(Self {
            event: row.event,
            matcher,
            policy,
            handler,
        })
    }
}

/// Registrations and non-fatal diagnostics from explicit settings files.
pub struct HooksSettings {
    entries: Vec<HookRegistration>,
    diagnostics: Vec<HookDiagnostic>,
}

impl HooksSettings {
    /// All supported handlers in order, after deduplication.
    pub fn entries(&self) -> &[HookRegistration] {
        &self.entries
    }
    /// All issues reported while loading. Empty on a clean load.
    pub fn diagnostics(&self) -> &[HookDiagnostic] {
        &self.diagnostics
    }
}

impl SessionBuilder {
    /// Attach file registrations after existing handlers. No settings are loaded automatically.
    pub fn hook_settings(self, settings: HooksSettings) -> Self {
        settings
            .entries
            .into_iter()
            .fold(self, |session, hook| hook.attach(session))
    }
}

type Listener = Arc<dyn Fn(HookDiagnostic) + Send + Sync>;
struct Project(PathBuf, Option<Listener>);
impl Files for Project {
    fn diagnostic(&self, item: &HookDiagnostic) {
        if let Some(listener) = &self.1 {
            listener(item.clone());
        }
    }

    fn resolve(&self, path: &str) -> String {
        self.0.join(path).to_string_lossy().into_owned()
    }
    fn read(&self, path: &str) -> Option<String> {
        std::fs::read(path)
            .ok()
            .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
    }

    fn matcher(&self, source: &str) -> Result<String, String> {
        crate::agent::lifecycle::compile_hook_regex(source)?;
        Ok(regex_name(source))
    }
    fn url(&self, value: &str) -> Result<(String, String), String> {
        let mut url = reqwest::Url::parse(value).map_err(|err| err.to_string())?;
        url.set_fragment(None);
        Ok((url.to_string(), format!("{}:", url.scheme())))
    }
    fn headers(&self, values: BTreeMap<String, String>) -> Result<BTreeMap<String, String>, String> {
        values
            .into_iter()
            .map(|(key, value)| {
                let name = reqwest::header::HeaderName::from_bytes(key.as_bytes()).map_err(|e| e.to_string())?;
                let value = value.trim();
                reqwest::header::HeaderValue::from_str(value).map_err(|e| e.to_string())?;
                Ok((name.to_string(), value.to_owned()))
            })
            .collect()
    }
}

/// Load only the given trusted files, in order. Paths are relative to the supplied project.
/// Background execution defaults to off. Read load diagnostics through HooksSettings::diagnostics.
pub fn load_hooks_settings(
    project: impl AsRef<Path>,
    files: impl IntoIterator<Item = impl AsRef<Path>>,
) -> Result<HooksSettings, Error> {
    load(project.as_ref(), files, None)
}

/// Settings sources and diagnostic sink. No files are read before calling load.
#[derive(Default)]
pub struct LoadHooksSettingsOptions {
    files: Vec<PathBuf>,
    project: Option<PathBuf>,
    listener: Option<Listener>,
}

impl LoadHooksSettingsOptions {
    /// Read these trusted files in order. The default list is empty.
    pub fn new(files: impl IntoIterator<Item = impl Into<PathBuf>>) -> Self {
        Self {
            files: files.into_iter().map(Into::into).collect(),
            ..Self::default()
        }
    }

    /// Resolve file names relative to this directory, defaulting to the process directory.
    pub fn project_dir(mut self, project: impl Into<PathBuf>) -> Self {
        self.project = Some(project.into());
        self
    }

    /// Receive issues while loading and during each registered callback. No listener by default.
    pub fn on_diagnostic(mut self, report: impl Fn(HookDiagnostic) + Send + Sync + 'static) -> Self {
        self.listener = Some(Arc::new(report));
        self
    }

    /// Load registrations, collecting non-fatal diagnostics even without a listener.
    pub fn load(self) -> Result<HooksSettings, Error> {
        let project = self.project.as_deref().unwrap_or_else(|| Path::new("."));
        load(project, self.files, self.listener)
    }
}

fn load(
    project: &Path,
    files: impl IntoIterator<Item = impl AsRef<Path>>,
    report: Option<Listener>,
) -> Result<HooksSettings, Error> {
    let project = Project(
        std::path::absolute(project).map_err(|e| Error::config(e.to_string()))?,
        report,
    );
    let paths = files
        .into_iter()
        .map(|path| path.as_ref().to_string_lossy().into_owned())
        .collect::<Vec<_>>();
    let (plan, diagnostics) = settings::load(&project.0.to_string_lossy(), &paths, cfg!(windows), &project)?;
    let entries = plan
        .into_iter()
        .map(|item| HookRegistration::build(&project, item))
        .collect::<Result<_, _>>()?;
    Ok(HooksSettings { entries, diagnostics })
}

fn regex_name(pattern: &str) -> String {
    let mut name = String::from("/");
    let mut class = false;
    let mut escaped = false;
    for ch in pattern.chars() {
        match ch {
            '/' if !class && !escaped => name.push_str("\\/"),
            '\n' => name.push_str("\\n"),
            '\r' => name.push_str("\\r"),
            _ => name.push(ch),
        }
        if !escaped && matches!(ch, '[' | ']') {
            class = ch == '[';
        }
        escaped = !escaped && ch == '\\';
    }
    name.push('/');
    name
}
