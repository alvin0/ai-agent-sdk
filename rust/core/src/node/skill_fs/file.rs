//! Filesystem skill plans over the discovery, activation and resource reader effects.
mod catalog;
use super::{config, run};
use crate::{
    io::{AbortController, Host},
    node::field,
    skill::sdk::{Skill, SkillError, SkillSummary},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{borrow::Cow, sync::Arc};

/// Persistable identity of a skill, independent of catalog ordering. A reference is
/// not permission to open a path. Resolve it under the current provider's roots.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FileReference {
    id: String,
    source: String,
    provider: String,
    locator: Locator,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Locator {
    skill_file: String,
    directory: String,
    revision: Revision,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Revision {
    size_bytes: u64,
    modified_ms: f64,
}

impl FileReference {
    /// Skill identifier within its catalog.
    pub fn id(&self) -> &str {
        &self.id
    }

    /// Configured label of the root that supplied this skill.
    pub fn source(&self) -> &str {
        &self.source
    }

    /// Identifier of the provider that recorded this reference.
    pub fn provider(&self) -> &str {
        &self.provider
    }

    pub(crate) fn same_owner(owner: &str, provider: &str) -> bool {
        owner == provider
    }

    /// Compare the owner, id and complete file revision, ignoring JSON key order.
    pub fn matches(&self, candidate: &Self) -> bool {
        self == candidate
    }
}

/// Match the identity fields of a catalog entry to a stored reference. Only
/// filesystem locators have a known schema. Foreign plugins own their opaque
/// locator's encoding, including field order and absence.
pub fn catalog_match(candidate: &Value, saved: &Value) -> bool {
    match (FileReference::deserialize(candidate), FileReference::deserialize(saved)) {
        (Ok(current), Ok(reference)) => reference.matches(&current),
        (Err(_), Err(_)) => {
            ["id", "source", "provider"]
                .iter()
                .all(|key| candidate.get(*key) == saved.get(*key))
                && candidate.get("locator").map(Value::to_string) == saved.get("locator").map(Value::to_string)
        }
        _ => false,
    }
}

/// A filesystem candidate with an opaque origin and revision. Only its provider may open it.
#[derive(Clone)]
pub struct FileCandidate {
    summary: SkillSummary,
    location: Value,
    reference: FileReference,
    owner: Arc<()>,
}
impl FileCandidate {
    /// Save this reference to locate the unchanged file after a restart.
    pub fn reference(&self) -> &FileReference {
        &self.reference
    }
}

impl std::ops::Deref for FileCandidate {
    type Target = SkillSummary;
    fn deref(&self) -> &SkillSummary {
        &self.summary
    }
}

/// Ordered explicit roots or project discovery. Home discovery is opt-in.
#[derive(Clone, Default)]
pub struct Files {
    owner: Arc<()>,
    roots: Option<Vec<Value>>,
    /// Project base. Empty resolves against the process working directory.
    pub cwd: String,
    /// Provider name. Defaults to filesystem.
    pub id: Option<String>,
    /// Search .agents/skills in the project by default.
    pub project_agents: Option<bool>,
    /// Search .dsh/skills in the project, off by default.
    pub project_dsh: bool,
    /// Include the personal skills directory, off by default.
    pub user_agents: bool,
    /// Optional list of permitted ids. An empty list blocks all candidates.
    pub allowed: Option<Vec<String>>,
    /// Maximum results. None selects 1024.
    pub max_candidates: Option<u32>,
    /// Maximum root entries per scan. None selects 4096.
    pub max_root_entries: Option<u32>,
}
impl Files {
    /// Create a provider with one explicit root and source label.
    pub fn new(root: String, source: String) -> Self {
        let mut files = Self::default();
        files.append(root, source);
        files
    }

    /// Append a lower-priority root for discovery.
    pub fn append(&mut self, root: String, source: String) {
        self.add_root(root, Some(source));
    }

    /// Append a root. An omitted label gets the same custom-N source as a string path.
    pub fn add_root(&mut self, root: String, source: Option<String>) {
        self.roots
            .get_or_insert_default()
            .push(json!({"path":root,"source":source}));
    }

    /// Use exactly the supplied roots, even if the list is empty.
    pub fn clear_roots(&mut self) {
        self.roots = Some(Vec::new());
    }

    /// Effective provider name.
    pub fn provider(&self) -> &str {
        self.id.as_deref().unwrap_or(super::DEFAULT_PROVIDER)
    }

    fn request(&self) -> Result<Value, SkillError> {
        let config = config(&json!({
            "id":self.id, "maxCandidates":self.max_candidates, "maxRootEntries":self.max_root_entries
        }))
        .map_err(SkillError::fault)?;
        let options = json!({"roots":self.roots, "includeProjectAgents":self.project_agents,
            "includeProjectDsh":self.project_dsh, "includeUserAgents":self.user_agents});
        Ok(json!({"config":config,"options":options,"allowed":self.allowed,"cwd":self.cwd,"windows":cfg!(windows)}))
    }

    /// Discover validated candidates without fetching their resource contents.
    pub async fn list(&self, host: &impl Host) -> Result<Vec<FileCandidate>, SkillError> {
        let input = self.request()?;
        let result = run(host, "list", &input, &AbortController::new().signal())
            .await
            .map_err(SkillError::fault)?;
        let rows: Vec<Value> = serde_json::from_value(result)?;
        rows.into_iter()
            .map(|location| {
                let summary: SkillSummary = serde_json::from_value(location.clone())?;

                Ok(FileCandidate {
                    summary,
                    reference: FileReference::deserialize(&location)?,
                    location,
                    owner: self.owner.clone(),
                })
            })
            .collect()
    }

    /// Look up a saved reference by discovery. Never issue I/O at a supplied path.
    pub async fn resolve(
        &self,
        host: &impl Host,
        reference: &FileReference,
    ) -> Result<Option<FileCandidate>, SkillError> {
        let mut lookup = self.clone();
        if !FileReference::same_owner(reference.provider(), self.provider())
            || lookup.allowed.as_ref().is_some_and(|ids| !ids.contains(&reference.id))
        {
            return Ok(None);
        }
        lookup.allowed = Some(vec![reference.id.clone()]);
        let discovered = lookup.list(host).await?;
        let saved = serde_json::to_value(reference)?;
        let entry = FileCatalog::select(&discovered, |item| {
            Ok::<_, SkillError>(Some((Cow::Borrowed(&item.location), Cow::Borrowed(&saved))))
        })?;
        Ok(entry.cloned())
    }

    /// Discover and load in precedence order, skipping files removed after discovery.
    pub async fn discover(&self, host: &impl Host) -> Result<Vec<Skill>, SkillError> {
        let mut definitions = Vec::new();
        for candidate in self.list(host).await? {
            if let Some(skill) = self.load(host, &candidate).await? {
                definitions.push(skill);
            }
        }
        Ok(definitions)
    }

    fn check(&self, item: &FileCandidate) -> Result<(), SkillError> {
        if !Arc::ptr_eq(&item.owner, &self.owner) {
            return Err(SkillError(unissued(self.provider())));
        }
        Ok(())
    }

    /// Read instructions and a manifest without opening the resources themselves.
    pub async fn load(&self, host: &impl Host, item: &FileCandidate) -> Result<Option<Skill>, SkillError> {
        self.check(item)?;
        let result = run(host, "load", &item.location, &AbortController::new().signal())
            .await
            .map_err(SkillError::fault)?;
        if result.is_null() {
            return Ok(None);
        }
        let skill = Skill::loaded(&result)?;
        if skill.summary.id != item.id {
            return Err(SkillError("Skill identity changed after discovery".into()));
        }
        Ok(Some(skill))
    }

    /// Resolve and bound a single relative resource under the discovered directory.
    pub async fn read_resource(
        &self,
        host: &impl Host,
        item: &FileCandidate,
        path: &str,
    ) -> Result<Option<String>, SkillError> {
        self.check(item)?;
        let input = json!({"id":item.id,"resource":path,"locator":field(&item.location,"locator")});
        let result = run(host, "resource", &input, &AbortController::new().signal())
            .await
            .map_err(SkillError::fault)?;
        Ok(result.as_str().map(str::to_owned))
    }
}

/// Versioned snapshot of the files advertised by a plugin. Order follows discovery.
pub struct FileCatalog {
    /// Digest of the published metadata and locators, excluding the bodies.
    pub revision: String,
    /// Candidates carrying references that can be revalidated before use.
    pub candidates: Vec<FileCandidate>,
}

pub(crate) fn published_fields() -> [&'static str; 8] {
    [
        "id",
        "name",
        "description",
        "whenToUse",
        "invocation",
        "source",
        "provider",
        "locator",
    ]
}

pub(crate) fn unissued(provider: &str) -> String {
    format!("skill provider '{provider}' received a candidate it did not issue")
}

type ReferencePair<'a> = (Cow<'a, Value>, Cow<'a, Value>);

impl FileCatalog {
    fn row(candidate: &FileCandidate) -> Value {
        Value::Object(
            published_fields()
                .into_iter()
                .filter_map(|key| {
                    candidate
                        .location
                        .get(key)
                        .cloned()
                        .map(|value| (key.to_owned(), value))
                })
                .collect(),
        )
    }

    pub(crate) fn select<'a, T, E>(
        candidates: &'a [T],
        mut identities: impl FnMut(&'a T) -> Result<Option<ReferencePair<'a>>, E>,
    ) -> Result<Option<&'a T>, E> {
        for item in candidates {
            if let Some((current, saved)) = identities(item)?
                && catalog_match(&current, &saved)
            {
                return Ok(Some(item));
            }
        }
        Ok(None)
    }
}

impl Files {
    /// List the same published fields and compute the same revision as the plugin.
    pub async fn catalog(&self, host: &impl Host) -> Result<FileCatalog, SkillError> {
        let candidates = self.list(host).await?;
        let rows = Value::Array(candidates.iter().map(FileCatalog::row).collect());
        let mut bytes = String::new();
        crate::js_json::write_value(&rows, &mut bytes, crate::js_json::js_number);
        let revision = super::catalog_revision(&bytes);
        Ok(FileCatalog { revision, candidates })
    }
}

/// Phase that requested a filesystem operation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum FileSystemSkillIoPhase {
    /// Listing lightweight candidates.
    Discovery,
    /// Loading a skill body or its resource manifest.
    Activation,
    /// Reading a single advertised resource.
    Resource,
}

/// Kind of bounded filesystem work performed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum FileSystemSkillIoOperation {
    /// Reading file bytes.
    Read,
    /// Listing directory entries.
    Scan,
}

/// Diagnostic delivered after a bounded read or directory scan.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileSystemSkillIoEvent {
    /// Reason for the operation.
    pub phase: FileSystemSkillIoPhase,
    /// Read or scan.
    pub operation: FileSystemSkillIoOperation,
    /// Path under the discovered skill root.
    pub path: String,
    /// Skill identifier, absent before identification.
    pub skill_id: Option<String>,
    /// Number of bytes read, zero on directory scans.
    pub bytes_read: u64,
    /// Number of entries inspected, absent for reads.
    pub entries_scanned: Option<u64>,
}
