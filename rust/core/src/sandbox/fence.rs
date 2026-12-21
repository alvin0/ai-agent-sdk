use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{
    grants::{self, Layer},
    path,
};

#[derive(Deserialize, Serialize)]
pub struct Cursor {
    normalized: String,
    link_depth: u32,
    tails: Vec<String>,
    ancestors: Vec<String>,
}

#[derive(Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Canonical {
    Done { path: String },
    Exists { path: String, cursor: Cursor },
    ReadLink { path: String, cursor: Cursor },
    Realpath { path: String, cursor: Cursor },
}

impl Cursor {
    fn start(path: &str, link_depth: u32, tails: Vec<String>) -> Canonical {
        let normalized = path::normalize(path);
        let ancestors = if link_depth < 32 {
            path::ancestors(&normalized)
        } else {
            Vec::new()
        };
        Self {
            normalized,
            link_depth,
            tails,
            ancestors,
        }
        .next()
    }

    fn next(mut self) -> Canonical {
        if let Some(path) = self.ancestors.pop() {
            Canonical::Exists { path, cursor: self }
        } else {
            let normalized = std::mem::take(&mut self.normalized);
            self.finish(normalized)
        }
    }

    fn tail(&self, path: &str) -> String {
        // The ancestor may have been normalized again while building the chain.
        super::json::utf16_suffix(&self.normalized, super::json::utf16_len(path))
            .trim_start_matches(['/', '\\'])
            .to_owned()
    }

    fn finish(self, mut path: String) -> Canonical {
        for tail in self.tails.into_iter().rev().filter(|tail| !tail.is_empty()) {
            path = path::normalize(&format!("{path}/{tail}"));
        }
        Canonical::Done { path }
    }
}

pub fn start(path: &str) -> Canonical {
    Cursor::start(path, 0, Vec::new())
}

pub fn advance(state: Canonical, response: &Value) -> Result<Canonical, String> {
    match state {
        Canonical::Done { .. } => Err("Sandbox path has already been resolved".into()),
        Canonical::Exists { path, cursor } => Ok(if response == true {
            Canonical::ReadLink { path, cursor }
        } else {
            cursor.next()
        }),
        Canonical::ReadLink { path, mut cursor } => {
            if let Some(link) = response.as_str() {
                let target = if path::absolute(link) {
                    link.to_owned()
                } else {
                    let parent = path::parent(&path).unwrap_or_else(|| path.clone());
                    format!("{parent}/{link}")
                };
                cursor.tails.push(cursor.tail(&path));
                Ok(Cursor::start(&target, cursor.link_depth + 1, cursor.tails))
            } else {
                Ok(Canonical::Realpath { path, cursor })
            }
        }
        Canonical::Realpath { path, mut cursor } => {
            let real = response
                .as_str()
                .ok_or("Sandbox path resolver returned a non-string realpath")?;
            cursor.tails.push(cursor.tail(&path));
            let normalized = if cursor.tails.last().is_some_and(String::is_empty) {
                path::normalize(real)
            } else {
                real.into()
            };
            Ok(cursor.finish(normalized))
        }
    }
}

pub fn access(target: &str, layers: &[Layer], baseline: &Value, requested: (&str, bool)) -> &'static str {
    let access = grants::access(target, layers.iter().map(|layer| &layer.entry), baseline);
    match (requested, access.as_str()) {
        (("read", _), Some("deny")) => "deny",
        (("read", _), _) | ((_, true), Some("write")) => "allow",
        ((_, false), Some("write")) => "check-alias",
        _ => "deny",
    }
}

pub fn aliased(count: f64) -> bool {
    count > 1.0
}
