use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::path::{self, Collator};

pub const BASELINE: &str = "read";
pub const PROTECTED: &[&str] = &[".git", ".hg", ".svn", ".ssh", ".aws", ".npmrc", ".netrc"];

#[derive(Clone, Deserialize, Serialize)]
pub struct Entry {
    pub path: String,
    pub access: Value,
}

#[derive(Clone, Deserialize, Serialize)]
pub struct Layer {
    #[serde(flatten)]
    pub entry: Entry,
    pub origin: String,
}

impl Layer {
    fn new(path: String, access: Value, origin: &str) -> Self {
        Self {
            entry: Entry { path, access },
            origin: origin.into(),
        }
    }
}

pub fn order(entries: Vec<Entry>, compare: &mut Collator<'_>) -> Vec<Entry> {
    let mut keyed: Vec<_> = entries
        .into_iter()
        .map(|mut entry| {
            entry.path = path::normalize(&entry.path);
            (path::depth(&entry.path), entry)
        })
        .collect();
    keyed.sort_by(|(left_depth, left), (right_depth, right)| {
        left_depth
            .cmp(right_depth)
            .then_with(|| compare(&left.path, &right.path))
    });
    keyed.into_iter().map(|(_, entry)| entry).collect()
}

pub fn access<'a>(target: &str, entries: impl DoubleEndedIterator<Item = &'a Entry>, baseline: &'a Value) -> &'a Value {
    let key = path::comparable(target);
    entries
        .rev()
        .find(|entry| path::contains_key(&path::comparable(&entry.path), &key))
        .map_or(baseline, |entry| &entry.access)
}

fn origin_rank(origin: &str) -> Option<usize> {
    ["mode", "protected", "entry", "restriction", "approval"]
        .iter()
        .position(|&name| name == origin)
}

fn access_rank(access: &Value) -> Option<usize> {
    ["deny", "read", "write"].iter().position(|&name| access == name)
}

struct Applied<'a> {
    baseline: &'a Value,
    layers: HashMap<String, (usize, Value)>,
    revision: usize,
}

impl<'a> Applied<'a> {
    fn new(baseline: &'a Value) -> Self {
        Self {
            baseline,
            layers: HashMap::new(),
            revision: 0,
        }
    }

    fn with(mut self, entries: impl Iterator<Item = &'a Entry>) -> Self {
        for entry in entries {
            self.apply(entry);
        }
        self
    }

    fn apply(&mut self, entry: &Entry) {
        self.revision += 1;
        self.layers
            .insert(path::comparable(&entry.path), (self.revision, entry.access.clone()));
    }

    fn at(&self, path: &str) -> &Value {
        let key = path::comparable(path);
        let prefixes = key
            .match_indices('/')
            .flat_map(|(index, _)| [key.get(..index), key.get(..=index)]);
        prefixes
            .chain([Some(key.as_str())])
            .flatten()
            .filter_map(|prefix| self.layers.get(prefix))
            .max_by_key(|(revision, _)| revision)
            .map_or(self.baseline, |(_, access)| access)
    }
}

fn collapse(mut layers: Vec<Layer>, baseline: &Value, compare: &mut Collator<'_>) -> Vec<Layer> {
    layers.sort_by(|left, right| {
        path::depth(&left.entry.path)
            .cmp(&path::depth(&right.entry.path))
            .then_with(|| origin_rank(&left.origin).cmp(&origin_rank(&right.origin)))
            .then_with(|| compare(&left.entry.path, &right.entry.path))
    });
    let mut seen = HashSet::new();
    let mut unique: Vec<_> = layers
        .into_iter()
        .rev()
        .filter(|layer| seen.insert(layer.entry.path.clone()))
        .collect();
    let mut applied = Applied::new(baseline);
    unique.reverse();
    unique.retain(|layer| {
        if applied.at(&layer.entry.path) == &layer.entry.access {
            return false;
        }
        applied.apply(&layer.entry);
        true
    });
    unique
}

fn intersect(
    standing: Vec<Layer>,
    restrictions: Vec<Entry>,
    baseline: &Value,
    compare: &mut Collator<'_>,
) -> Vec<Layer> {
    if restrictions.is_empty() {
        return standing;
    }
    let boundaries = order(
        standing
            .iter()
            .map(|layer| layer.entry.clone())
            .chain(restrictions.iter().cloned())
            .collect(),
        compare,
    );
    let restrictions = order(restrictions, compare);
    let standing = Applied::new(baseline).with(standing.iter().map(|layer| &layer.entry));
    let write = json!("write");
    let restrictions = Applied::new(&write).with(restrictions.iter());
    let mut applied = Applied::new(baseline);
    let mut seen = HashSet::new();
    let mut layers = Vec::new();
    for boundary in boundaries {
        let path = boundary.path;
        if !seen.insert(path.clone()) {
            continue;
        }
        let existing = standing.at(&path);
        let limit = restrictions.at(&path);
        let ranks = (access_rank(existing), access_rank(limit));
        let access = if matches!(ranks, (Some(left), Some(right)) if left <= right) {
            existing
        } else {
            limit
        };
        if applied.at(&path) != access {
            let layer = Layer::new(path, access.clone(), "restriction");
            applied.apply(&layer.entry);
            layers.push(layer);
        }
    }
    layers
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Options {
    pub temp_roots: Option<Vec<String>>,
    pub protect_subpaths: Option<bool>,
    pub denied_paths: Option<Vec<String>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Policy {
    mode: String,
    pub(super) workspace_root: String,
    pub baseline: Option<Value>,
    entries: Option<Vec<Entry>>,
    restrictions: Option<Vec<Entry>>,
    approved_entries: Option<Vec<Entry>>,
}

pub fn plan(policy: Policy, options: Options, compare: &mut Collator<'_>) -> Vec<Layer> {
    let mut standing = Vec::new();
    if policy.mode == "workspace-write" {
        for root in std::iter::once(policy.workspace_root).chain(options.temp_roots.unwrap_or_default()) {
            let root = path::normalize(&root);
            if options.protect_subpaths != Some(false) {
                standing.extend(
                    PROTECTED
                        .iter()
                        .map(|name| Layer::new(path::join(&root, &[name]), json!("read"), "protected")),
                );
            }
            standing.push(Layer::new(root, json!("write"), "mode"));
        }
    }
    standing.extend(
        options
            .denied_paths
            .unwrap_or_default()
            .iter()
            .map(|path| Layer::new(path::normalize(path), json!("deny"), "protected")),
    );
    // A protected child follows the platform denial at the same path and origin.
    standing.sort_by_key(|layer| layer.origin != "protected" || layer.entry.access != "deny");
    standing.extend(
        order(policy.entries.unwrap_or_default(), compare)
            .into_iter()
            .map(|entry| Layer {
                entry,
                origin: "entry".into(),
            }),
    );
    let baseline = policy.baseline.unwrap_or_else(|| json!(BASELINE));
    let standing = collapse(standing, &baseline, compare);
    let restrictions = order(policy.restrictions.unwrap_or_default(), compare);
    let mut layers = intersect(standing, restrictions, &baseline, compare);
    layers.extend(
        order(policy.approved_entries.unwrap_or_default(), compare)
            .into_iter()
            .map(|entry| Layer {
                entry,
                origin: "approval".into(),
            }),
    );
    collapse(layers, &baseline, compare)
}

pub fn writable(layers: &[Layer]) -> Vec<&str> {
    layers
        .iter()
        .filter(|layer| layer.entry.access == "write")
        .map(|layer| layer.entry.path.as_str())
        .collect()
}

pub fn paths_where(layers: &[Layer], predicate: impl Fn(&Value) -> bool) -> Vec<&str> {
    layers
        .iter()
        .filter(|layer| predicate(&layer.entry.access))
        .map(|layer| layer.entry.path.as_str())
        .collect()
}
