//! Batch the locale-dependent ordering effect. Only unapproved, request-only
//! lists are eligible. The ordinary resolver handles malformed inputs, approvals,
//! deployment entries and errors so validation precedence stays unchanged.

use std::{borrow::Cow, collections::BTreeMap};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{json, path, policy};

#[derive(Deserialize)]
struct Request<'a> {
    #[serde(borrow)]
    entries: Vec<Restriction<'a>>,
    #[serde(default, rename = "borrowEntries")]
    borrow_entries: bool,
    #[serde(flatten)]
    fields: serde_json::Map<String, Value>,
}

#[derive(Deserialize, Serialize)]
struct Restriction<'a> {
    #[serde(borrow)]
    path: Cow<'a, str>,
    #[serde(borrow)]
    access: Cow<'a, str>,
}

#[derive(Serialize)]
struct Packet<'a> {
    value: Value,
    groups: Vec<Vec<Restriction<'a>>>,
}

pub(super) fn project(input: &str) -> Option<String> {
    let text = json::into_rust(input);
    let (request, defaults): (Request<'_>, Value) = serde_json::from_str(&text).ok()?;
    if request.entries.is_empty() || defaults.get("entries").is_some() || request.fields.contains_key("sessionId") {
        return None;
    }
    let value = policy::resolve(&Value::Object(request.fields), &defaults, None, &mut |_, _| {
        std::cmp::Ordering::Equal
    })
    .ok()?;
    // The host owns an isolated scalar snapshot. If there is just one
    // collation group and no normalization, let it sort those copies.
    if request.borrow_entries && single_group(&request.entries) {
        return Some(json::into_js(
            serde_json::json!({"value": value, "borrowEntries": true}).to_string(),
        ));
    }
    let mut groups = BTreeMap::<usize, Vec<Restriction<'_>>>::new();
    for mut entry in request.entries {
        if entry.access == "write" {
            return None;
        }
        let depth = if path::canonical_posix(&entry.path) {
            if entry.path == "/" {
                0
            } else {
                entry.path.bytes().filter(|&b| b == b'/').count()
            }
        } else {
            entry.path = Cow::Owned(path::normalize(&entry.path));
            path::depth(&entry.path)
        };
        groups.entry(depth).or_default().push(entry);
    }
    let packet = Packet {
        value,
        groups: groups.into_values().collect(),
    };
    serde_json::to_string(&packet).ok().map(json::into_js)
}

// No flattened defaults map or response tree for a canonical, unapproved list.
// Escaped surrogate halves and noncanonical paths use the lossless resolver.
pub(super) fn index(input: &str) -> Option<u32> {
    let (root, selectors, entries): (&str, i32, Vec<Restriction<'_>>) = serde_json::from_str(input).ok()?;
    if entries.is_empty()
        || !single_group(&entries)
        || entries.iter().any(|entry| !matches!(&*entry.access, "read" | "deny"))
    {
        return None;
    }
    Some(policy::scalar_choice(root, selectors))
}

fn single_group(entries: &[Restriction<'_>]) -> bool {
    let mut depth = None;
    entries.iter().all(|entry| {
        if entry.access == "write" || !path::canonical_posix(&entry.path) {
            return false;
        }
        let next = if entry.path == "/" {
            0
        } else {
            entry.path.bytes().filter(|&b| b == b'/').count()
        };
        *depth.get_or_insert(next) == next
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn borrowing_requires_one_unchanged_non_granting_group() {
        let rows = r#"[{"borrowEntries":true,"entries":[{"path":"/a","access":"deny"},
            {"path":"/b","access":"read"}]},{"mode":"read-only","workspaceRoot":"/"}]"#;
        let borrowed = |input: &str| project(input).is_some_and(|packet| packet.contains(r#""borrowEntries":true"#));
        assert!(borrowed(rows));
        assert!(!borrowed(&rows.replace("/a", "/a/b")));
        assert!(!borrowed(&rows.replace("/a", "/")));
        assert!(!borrowed(&rows.replace("/a", "/a/../x")));
        assert!(!borrowed(&rows.replace("read", "write")));
    }

    #[test]
    fn collation_groups_preserve_normalized_depth_and_stable_ties() {
        let rows = r#"[{"entries":[{"path":"/b/z","access":"read"},
            {"path":"/b/../d","access":"deny"},
            {"path":"/a","access":"read"}]},{"mode":"read-only","workspaceRoot":"/"}]"#;
        let value = project(rows)
            .and_then(|s| serde_json::from_str::<Value>(&s).ok())
            .unwrap_or_default();
        assert_eq!(value.pointer("/groups/0/0/path").and_then(Value::as_str), Some("/d"));
        assert_eq!(value.pointer("/groups/0/1/path").and_then(Value::as_str), Some("/a"));
        assert_eq!(value.pointer("/groups/1/0/path").and_then(Value::as_str), Some("/b/z"));
        assert!(project(&rows.replace("deny", "write")).is_none());
    }
}
