use crate::io::{AbortSignal, Host, HostError, Value};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::HashSet;

#[derive(Serialize)]
pub struct Scan {
    pub aliased: Vec<String>,
    pub complete: bool,
    pub examined: u32,
}

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct Limits {
    pub max_entries: Option<f64>,
    pub max_depth: Option<f64>,
}

struct Walker<'a, H> {
    host: &'a H,
    signal: &'a AbortSignal,
    limits: Limits,
    result: Scan,
}

struct Entry {
    path: String,
    depth: u32,
    names: std::vec::IntoIter<Value>,
}

pub async fn scan(
    host: &impl Host,
    signal: &AbortSignal,
    roots: Vec<String>,
    limits: Limits,
) -> Result<Scan, HostError> {
    let mut walk = Walker {
        host,
        signal,
        limits,
        result: Scan {
            aliased: Vec::new(),
            complete: true,
            examined: 0,
        },
    };
    let mut canonical = Vec::new();
    let mut seen = HashSet::new();
    for root in roots {
        if let Some(Value::String(real)) = walk.file_effect("canonical", &root).await?
            && seen.insert(real.clone())
        {
            canonical.push(real);
        }
    }
    for root in canonical {
        let Some(stat) = walk.file_effect("lstat", &root).await? else {
            continue;
        };
        walk.result.examined += 1;
        if stat.get("directory") == Some(&Value::Bool(true)) {
            walk.directory(root).await?;
        } else {
            walk.check_file(&stat, root);
        }
    }
    Ok(walk.result)
}

impl<H: Host> Walker<'_, H> {
    async fn file_effect(&mut self, effect: &str, path: &str) -> Result<Option<Value>, HostError> {
        let callback = format!("sandbox.profile.{effect}");
        match self.host.call(&callback, json!(path), self.signal).await {
            Err(error @ HostError::Aborted(_)) => Err(error),
            Err(_) | Ok(Value::Null) => {
                self.result.complete = false;
                Ok(None)
            }
            Ok(value) => Ok(Some(value)),
        }
    }

    async fn entries(&mut self, path: String, depth: u32) -> Result<Option<Entry>, HostError> {
        if f64::from(depth) > self.limits.max_depth.unwrap_or(24.0) {
            self.result.complete = false;
            return Ok(None);
        }
        Ok(match self.file_effect("readdir", &path).await? {
            Some(Value::Array(names)) => Some(Entry {
                path,
                depth,
                names: names.into_iter(),
            }),
            _ => None,
        })
    }

    async fn directory(&mut self, root: String) -> Result<(), HostError> {
        let mut stack: Vec<_> = self.entries(root, 0).await?.into_iter().collect();
        while let Some(current) = stack.last_mut() {
            let Some(next) = current.names.next() else {
                stack.pop();
                continue;
            };
            if f64::from(self.result.examined) >= self.limits.max_entries.unwrap_or(50_000.0) {
                self.result.complete = false;
                break;
            }
            self.result.examined += 1;
            let path = self.join(&current.path, next).await?;
            let Some(stat) = self.file_effect("lstat", &path).await? else {
                continue;
            };
            if stat.get("link") == Some(&Value::Bool(true)) {
                continue;
            }
            if stat.get("directory") == Some(&Value::Bool(true)) {
                let child = self.entries(path, current.depth + 1).await?;
                stack.extend(child);
            } else {
                self.check_file(&stat, path);
            }
        }
        Ok(())
    }

    async fn join(&self, path: &str, child: Value) -> Result<String, HostError> {
        if let Value::String(path) = self
            .host
            .call("sandbox.profile.join", json!([path, child]), self.signal)
            .await?
        {
            return Ok(path);
        }
        Err(HostError::Other("Sandbox alias path effect returned no path".into()))
    }

    fn check_file(&mut self, stat: &Value, path: String) {
        if stat.get("file") == Some(&Value::Bool(true))
            && stat.get("nlink").and_then(Value::as_u64).is_some_and(|count| count > 1)
        {
            self.result.aliased.push(path);
        }
    }
}
