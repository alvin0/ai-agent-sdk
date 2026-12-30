//! Instruction sources shared by Rust applications and the TypeScript resolver.
use super::{discovery, field, options, state, text};
use crate::{
    io::{HostError, bridge::callback_error},
    run_engine::agent::{
        Error,
        context::{ContextSectionState, ResolveContext},
    },
};
use serde_json::{Value, json};

/// Directory lookup options for the project resolver.
#[derive(Default)]
pub struct ProjectOptions {
    /// Plain file names to try, initially AGENTS.override.md and AGENTS.md.
    pub file_names: Option<Vec<String>>,
    /// Project root markers. Defaults to .git.
    pub project_root_markers: Option<Vec<String>>,
    /// Include every matching file in a directory. Defaults to the first match.
    pub all_files: bool,
    /// Include directories visited by successful file tools, by default true.
    pub nested: Option<bool>,
    /// Introductory text before the first rule. Defaults to the SDK workspace notice.
    pub intro: Option<String>,
    /// Maximum combined UTF-8 bytes, default 65536.
    pub max_bytes: Option<u32>,
    /// Maximum size of any file. Defaults to max_bytes.
    pub max_file_bytes: Option<u32>,
    /// Nested directory limit per conversation, default 256.
    pub max_nested_dirs: Option<u32>,
    /// Most recently used scopes retained, default 64.
    pub max_tracked_scopes: Option<u32>,
}

/// The registered configuration and per-conversation file discovery state.
pub struct Project {
    config: Value,
    scopes: Value,
}

fn error(value: Value) -> Error {
    Error::config(text(&value, "message"))
}

impl Project {
    /// Resolve defaults before doing any I/O.
    pub fn new(cwd: &str, input: ProjectOptions) -> Result<Self, Error> {
        let mut options_value = json!({"fileNames":input.file_names,"projectRootMarkers":input.project_root_markers,
            "perDirectory":if input.all_files{"all"}else{"first"},"nested":input.nested,
            "intro":input.intro,"maxBytes":input.max_bytes,"maxFileBytes":input.max_file_bytes,
            "maxNestedDirs":input.max_nested_dirs,"maxTrackedScopes":input.max_tracked_scopes});
        if let Some(fields) = options_value.as_object_mut() {
            fields.retain(|_, value| !value.is_null());
        }
        let config = options(&json!({"cwd":cwd,"options":options_value})).map_err(error)?;
        Ok(Self {
            config,
            scopes: json!([]),
        })
    }

    /// Registered section id, project-instructions by default.
    pub fn id(&self) -> &str {
        text(&self.config, "id")
    }

    /// Notice when the last instruction file disappears.
    pub fn retraction(&self) -> &str {
        text(&self.config, "retractionText")
    }

    /// Update the directory set before awaiting filesystem reads.
    pub fn begin(
        &mut self,
        context: &ResolveContext,
        sep: &str,
        resolve: impl Fn(Value) -> Result<Value, HostError>,
    ) -> Result<Search, Error> {
        let scope = json!(context.scope);
        let mut data = state(
            "begin",
            &json!({"scopes":self.scopes,"scope":scope,
            "maxTrackedScopes":field(&self.config,"maxTrackedScopes")}),
        );
        let entry = discovery::track(
            &json!({"config":self.config,"entry":field(&data,"entry"),
            "touches":context.touches,"sep":sep}),
            &mut |op, args| match op {
                "resolve" => resolve(args).map_err(callback_error),
                _ => Ok(Value::Null),
            },
        )
        .map_err(error)?;
        let scopes = data
            .get_mut("scopes")
            .and_then(Value::as_array_mut)
            .ok_or_else(|| Error::config("Missing project instruction scope"))?;
        if let Some(current) = scopes.last_mut() {
            *current = entry.clone();
        }
        self.scopes = Value::Array(std::mem::take(scopes));
        Ok(Search(
            json!({"config":self.config,"dirs":field(&entry,"dirs"),"sep":sep}),
        ))
    }
}

/// Instructions discovered on disk.
pub struct Discovery {
    /// Files used in the final state. Empty when no rule fits.
    pub loaded: Vec<String>,
    /// Section text and stable revision. None retracts an earlier result.
    pub state: Option<ContextSectionState>,
}

/// A snapshot of one scope's search plan. No locks are needed while reading files.
pub struct Search(Value);

impl Search {
    /// Perform root discovery and bounded reads using the host's path and filesystem operations.
    pub async fn discover<F: Future<Output = Result<Value, HostError>>>(
        self,
        io: impl Fn(&'static str, Value) -> F,
    ) -> Result<Discovery, Error> {
        let operation = |name, data| {
            let future = io(name, data);
            async move { future.await.map_err(callback_error) }
        };
        let value = discovery::resolve_scope(&operation, "resolve", &self.0)
            .await
            .map_err(error)?;
        let state = serde_json::from_value(field(&value, "state").clone()).map_err(|e| Error::config(e.to_string()))?;
        let loaded =
            serde_json::from_value(field(&value, "loaded").clone()).map_err(|e| Error::config(e.to_string()))?;
        Ok(Discovery { state, loaded })
    }
}
