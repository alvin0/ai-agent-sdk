//! Instruction sources shared by Rust applications and the TypeScript resolver.
use super::{discovery, field, options, state, text};
use crate::{
    io::{HostError, bridge::callback_error},
    run_engine::agent::{
        Error,
        context::{ContextSectionScope, ContextSectionState, ContextToolTouch, ResolveContext},
    },
};
use serde_json::{Value, json};

/// Directory lookup options for the project resolver.
#[derive(Default)]
pub struct ProjectOptions {
    /// Override the project-instructions section id.
    pub id: Option<String>,
    /// Override the standard workspace retraction notice.
    pub retraction_text: Option<String>,
    /// Optional instructions read before the project root.
    pub global_file: Option<String>,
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
    next: u64,
}

fn error(value: Value) -> Error {
    Error::config(text(&value, "message"))
}

impl Project {
    /// Resolve defaults before doing any I/O.
    pub fn new(cwd: &str, input: ProjectOptions) -> Result<Self, Error> {
        let mut options_value = json!({
            "id":input.id,"retractionText":input.retraction_text,"globalFile":input.global_file,
            "fileNames":input.file_names,"projectRootMarkers":input.project_root_markers,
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
            next: 0,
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

    /// Claim a scope before calling the application. Reuse its generation while it stays in the cache.
    pub fn start(&mut self, scope: &ContextSectionScope, sep: &str) -> Search {
        self.next = self.next.wrapping_add(1);
        let data = state(
            "begin",
            &json!({"scopes":self.scopes,"scope":scope,"id":self.next,
            "maxTrackedScopes":field(&self.config,"maxTrackedScopes")}),
        );
        self.scopes = field(&data, "scopes").clone();
        Search {
            scope: scope.clone(),
            entry: field(&data, "entry").clone(),
            config: self.config.clone(),
            sep: sep.to_owned(),
        }
    }

    /// Record one path against the latest directories of this generation.
    /// The optional limit notice is delivered outside the lock.
    pub fn track(
        &mut self,
        search: &mut Search,
        path: &str,
        resolve: impl Fn(Value) -> Result<Value, HostError>,
    ) -> Result<Option<u32>, Error> {
        let active = self
            .scopes
            .as_array_mut()
            .into_iter()
            .flatten()
            .find(|scope| field(scope, "id") == field(&search.entry, "id"));
        let mut entry = active.as_deref().unwrap_or(&search.entry).clone();
        let mut dirs = super::array(&entry, "dirs").to_vec();
        let paths = discovery::below(&self.config, path, &search.sep, &mut |_, args| {
            resolve(args).map_err(callback_error)
        })
        .map_err(error)?;
        let max = field(&self.config, "maxNestedDirs").as_u64().unwrap_or_default();
        let report = discovery::include(&mut entry, &mut dirs, paths, max);
        super::put(&mut entry, "dirs", Value::Array(dirs));
        if let Some(current) = active {
            current.clone_from(&entry);
        }
        search.entry = entry;
        Ok(report.then(|| u32::try_from(max).unwrap_or(u32::MAX)))
    }

    /// Publish diagnostics only to the originating generation, without refreshing its recency.
    pub fn complete(&mut self, search: &Search, result: &Discovery) {
        let data = state(
            "complete",
            &json!({"scopes":self.scopes,"scope":search.scope,
            "id":field(&search.entry,"id"),"loaded":result.loaded}),
        );
        self.scopes = field(&data, "scopes").clone();
    }

    /// Files rendered during the last completed resolution, empty for an unknown scope.
    pub fn loaded(&self, scope: &ContextSectionScope) -> Vec<String> {
        let paths = state("loaded", &json!({"scopes":self.scopes,"scope":scope}));
        paths
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect()
    }

    /// Track default paths before awaiting filesystem reads.
    pub fn begin(
        &mut self,
        context: &ResolveContext,
        sep: &str,
        resolve: impl Fn(Value) -> Result<Value, HostError>,
    ) -> Result<Search, Error> {
        let mut search = self.start(&context.scope, sep);
        for touch in search.touches(context) {
            if let Some(path) = super::touch_path(touch.failed, &touch.raw_arguments) {
                self.track(&mut search, &path, &resolve)?;
            }
        }
        Ok(search)
    }
}

/// Inclusive chain for normalized absolute directories, falling back to the root alone.
pub fn ancestors(root: &str, cwd: &str, sep: &str) -> Vec<String> {
    discovery::chain(root, cwd, sep)
        .unwrap_or_else(|| vec![root])
        .into_iter()
        .map(str::to_owned)
        .collect()
}

/// Directories for an absolute file below the working directory.
pub fn descendants(base: &str, target: &str, sep: &str) -> Vec<String> {
    discovery::descendants(base, target, sep)
}

/// Search upward for the nearest marker. Fall back to the starting directory.
pub async fn find_root<F: Future<Output = Result<Value, HostError>>>(
    cwd: &str,
    markers: &[&str],
    sep: &str,
    io: impl Fn(&'static str, Value) -> F,
) -> Result<String, Error> {
    let operation = |name, data| {
        let future = io(name, data);
        async move { future.await.map_err(callback_error) }
    };
    let names: Vec<_> = markers.iter().map(|name| json!(name)).collect();
    let result = discovery::root(&operation, cwd, (&names, sep)).await.map_err(error)?;
    Ok(result.as_str().unwrap_or(cwd).to_owned())
}

/// Instructions discovered on disk.
pub struct Discovery {
    /// Files used in the final state. Empty when no rule fits.
    pub loaded: Vec<String>,
    /// Section text and stable revision. None retracts an earlier result.
    pub state: Option<ContextSectionState>,
}

/// A snapshot of one scope's search plan. No locks are needed while reading files.
pub struct Search {
    config: Value,
    scope: ContextSectionScope,
    entry: Value,
    sep: String,
}

impl Search {
    /// Application callbacks run on every touch when nested instructions are enabled.
    pub fn touches<'a>(&self, context: &'a ResolveContext) -> &'a [ContextToolTouch] {
        if discovery::nested(&self.config) {
            &context.touches
        } else {
            &[]
        }
    }

    /// Perform root discovery and bounded reads using the host's path and filesystem operations.
    pub async fn discover<F: Future<Output = Result<Value, HostError>>>(
        &self,
        io: impl Fn(&'static str, Value) -> F,
    ) -> Result<Discovery, Error> {
        let operation = |name, data| {
            let future = io(name, data);
            async move { future.await.map_err(callback_error) }
        };
        let value = discovery::resolve_scope(
            &operation,
            "resolve",
            &json!({"config":self.config,"dirs":field(&self.entry,"dirs"),"sep":self.sep}),
        )
        .await
        .map_err(error)?;
        let state = serde_json::from_value(field(&value, "state").clone()).map_err(|e| Error::config(e.to_string()))?;
        let loaded =
            serde_json::from_value(field(&value, "loaded").clone()).map_err(|e| Error::config(e.to_string()))?;
        Ok(Discovery { state, loaded })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_late_read_cannot_publish_to_a_recreated_conversation() -> Result<(), Error> {
        let options = ProjectOptions {
            max_tracked_scopes: Some(1),
            ..ProjectOptions::default()
        };
        let mut project = Project::new("/work", options)?;
        let one = ContextSectionScope::new("coder", "one");
        let two = ContextSectionScope::new("coder", "two");
        let old = project.start(&one, "/");
        let other = project.start(&two, "/");
        let fresh = project.start(&one, "/");
        let read = |name: &str| Discovery {
            loaded: vec![name.to_owned()],
            state: None,
        };
        project.complete(&fresh, &read("fresh"));
        project.complete(&other, &read("other"));
        project.complete(&old, &read("old"));
        assert_eq!(project.loaded(&one), ["fresh"]);
        assert!(project.loaded(&two).is_empty());
        Ok(())
    }
}
