use std::{cmp::Ordering, collections::HashSet};

fn separator(character: char) -> bool {
    matches!(character, '/' | '\\')
}

fn drive(path: &str) -> bool {
    matches!(path.as_bytes(), [letter, b':', b'/' | b'\\', ..] if letter.is_ascii_alphabetic())
}

pub fn win32(path: &str) -> bool {
    drive(path)
        || path.strip_prefix("\\\\").is_some_and(|body| {
            let mut segments = body.split(separator);
            segments.next().is_some_and(|server| !server.is_empty())
                && segments.next().is_some_and(|share| !share.is_empty())
        })
}

pub fn absolute(path: &str) -> bool {
    path.starts_with('/') || win32(path)
}

fn prefix_len(path: &str, windows: bool) -> usize {
    if windows {
        if drive(path) {
            return 3;
        }
        if let Some(unc) = path.strip_prefix("//") {
            let mut segments = unc.split('/');
            if let (Some(server), Some(share)) = (segments.next(), segments.next()) {
                return 4 + server.len() + share.len();
            }
        }
    }
    usize::from(path.starts_with('/'))
}

pub(super) fn canonical_posix(path: &str) -> bool {
    path == "/"
        || path
            .strip_prefix('/')
            .is_some_and(|body| body.split('/').all(|part| !matches!(part, "" | "." | "..")))
}

pub fn normalize(path: &str) -> String {
    if path.is_empty() {
        return String::new();
    }
    let windows = win32(path);
    let unified = if windows {
        path.replace('\\', "/")
    } else {
        path.to_owned()
    };
    let prefix_len = prefix_len(&unified, windows);
    let mut prefix = unified.get(..prefix_len).unwrap_or(&unified).to_owned();
    if windows && drive(&unified) {
        prefix.make_ascii_uppercase();
    } else if windows && prefix.starts_with("//") && !prefix.ends_with('/') {
        prefix.push('/');
    }
    let mut resolved = Vec::new();
    for segment in unified.get(prefix_len..).unwrap_or_default().split('/') {
        match segment {
            "" | "." => {}
            ".." => {
                if resolved.pop().is_none() && prefix.is_empty() {
                    resolved.push("..");
                }
            }
            _ => resolved.push(segment),
        }
    }
    if resolved.is_empty() && prefix.is_empty() {
        return ".".into();
    }
    prefix.push_str(&resolved.join("/"));
    prefix
}

fn body(path: &str) -> Option<&str> {
    path.get(prefix_len(path, win32(path))..)
        .filter(|body| !body.is_empty())
}

pub fn segments(path: &str) -> Vec<String> {
    body(&normalize(path)).map_or_else(Vec::new, |body| body.split('/').map(str::to_owned).collect())
}

pub fn depth(path: &str) -> usize {
    body(&normalize(path)).map_or(0, |body| body.split('/').count())
}

pub fn comparable(path: &str) -> String {
    let path = normalize(path);
    if win32(&path) { path.to_lowercase() } else { path }
}

pub fn contains(root: &str, candidate: &str) -> bool {
    contains_key(&comparable(root), &comparable(candidate))
}

pub fn contains_key(root: &str, candidate: &str) -> bool {
    candidate
        .strip_prefix(root)
        .is_some_and(|tail| tail.is_empty() || root.ends_with('/') || tail.starts_with('/'))
}

pub fn join(base: &str, parts: &[&str]) -> String {
    if parts.is_empty() {
        return normalize(base);
    }
    let separator = if base.ends_with('/') { "" } else { "/" };
    normalize(&format!("{base}{separator}{}", parts.join("/")))
}

pub fn parent(path: &str) -> Option<String> {
    let normalized = normalize(path);
    let prefix = normalized.get(..prefix_len(&normalized, win32(&normalized)))?;
    if normalized == prefix {
        return None;
    }
    let (parent, _) = normalized.rsplit_once('/')?;
    Some(
        if parent.len() < prefix.len() || parent.is_empty() {
            prefix
        } else {
            parent
        }
        .into(),
    )
}

pub fn ancestors(path: &str) -> Vec<String> {
    let mut chain = vec![normalize(path)];
    while let Some(next) = chain.last().and_then(|path| parent(path)) {
        chain.push(next);
    }
    chain.reverse();
    chain
}

pub type Collator<'a> = dyn FnMut(&str, &str) -> Ordering + 'a;

pub fn dedupe(roots: impl Iterator<Item = String>, compare: &mut Collator<'_>) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut sorted: Vec<_> = roots
        .map(|root| normalize(&root))
        .filter(|root| seen.insert(root.clone()))
        .map(|root| (depth(&root), root))
        .collect();
    sorted.sort_by(|(a, left), (b, right)| a.cmp(b).then_with(|| compare(left, right)));
    let mut kept: Vec<String> = Vec::new();
    for (_, root) in sorted {
        if !kept.iter().any(|existing| contains(existing, &root)) {
            kept.push(root);
        }
    }
    kept
}
