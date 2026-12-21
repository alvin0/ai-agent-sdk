use super::profile::{Profile, ProfileFs};
use crate::{
    io::{AbortSignal, Host, HostError},
    sandbox::grants,
};
use std::collections::{HashMap, VecDeque};

pub const PROGRAM: &str = "/usr/bin/sandbox-exec";
pub const DENIAL_SIGNATURES: &[&str] = &["operation not permitted", "permission denied"];
const BASE: &str = "(version 1) (allow default) (deny file-write*) (allow file-write* (literal \"/dev/null\"))";

pub fn probe() -> [&'static str; 3] {
    ["-p", BASE, "true"]
}

pub async fn profile(host: &impl Host, signal: &AbortSignal, input: Profile) -> Result<Vec<String>, HostError> {
    let fs = ProfileFs::new(host, signal);
    let mut forms = vec![BASE.to_owned()];
    if input.network != "allow-all" {
        forms.push("(deny network*)".into());
        if input.network == "loopback" {
            forms.push("(allow network* (remote ip \"localhost:*\"))".into());
        }
    }
    let layers = fs.resolve_layers(input.layers).await?;
    for layer in &layers {
        let subpath = format!("(subpath {})", quote(&layer.path));
        let writes = if layer.access == "write" { "allow" } else { "deny" };
        forms.push(format!("({writes} file-write* {subpath})"));
        if layer.access == "deny" {
            forms.push(format!("(deny file-read* {subpath})"));
            forms.push(format!("(deny network-outbound {subpath})"));
        } else {
            forms.push(format!("(allow file-read* {subpath})"));
        }
    }
    for alias in input.aliases {
        if grants::access(&alias, layers.iter(), &input.baseline) == "write" {
            let path = quote(&fs.realpath(&alias).await?);
            forms.push(format!("(deny file-write* (literal {path}))"));
        }
    }
    Ok(vec!["-p".into(), forms.join(" ")])
}

fn quote(path: &str) -> String {
    format!("\"{}\"", path.replace('\\', "\\\\").replace('"', "\\\""))
}

#[derive(Default)]
pub struct ProfileCache {
    entries: HashMap<String, (bool, usize)>,
    order: VecDeque<String>,
    bytes: usize,
}

impl ProfileCache {
    pub fn get(&self, profile: &str) -> Option<bool> {
        self.entries.get(profile).map(|(accepted, _)| *accepted)
    }

    pub fn insert(&mut self, profile: String, units: usize, accepted: bool) {
        const MAX_BYTES: usize = 1_048_576;
        const MAX_PROFILES: usize = 128;
        let bytes = units.saturating_mul(2);
        if bytes > MAX_BYTES || self.entries.contains_key(&profile) {
            return;
        }
        while self.entries.len() >= MAX_PROFILES || self.bytes + bytes > MAX_BYTES {
            let Some(oldest) = self.order.pop_front() else { break };
            if let Some((_, bytes)) = self.entries.remove(&oldest) {
                self.bytes -= bytes;
            }
        }
        self.bytes += bytes;
        self.order.push_back(profile.clone());
        self.entries.insert(profile, (accepted, bytes));
    }
}
