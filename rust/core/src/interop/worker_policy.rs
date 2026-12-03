const SLASH: u16 = b'/' as u16;
const BACKSLASH: u16 = b'\\' as u16;
const DOT: u16 = b'.' as u16;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WriteScopeError {
    Absolute,
    EscapesWorkspace,
    WholeWorkspace,
}

impl core::fmt::Display for WriteScopeError {
    fn fmt(&self, formatter: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        formatter.write_str(match self {
            Self::Absolute => "a worker write scope must be workspace-relative",
            Self::EscapesWorkspace => "a worker write scope must not escape the workspace",
            Self::WholeWorkspace => "a worker write scope must name a file or directory, not the whole workspace",
        })
    }
}

impl core::error::Error for WriteScopeError {}

/// Normalize a trimmed workspace-relative path while preserving UTF-16 identity.
pub fn normalize_write_scope(scope: &[u16]) -> Result<Vec<u16>, WriteScopeError> {
    if scope.first().is_some_and(|first| is_separator(*first)) || has_drive_prefix(scope) {
        return Err(WriteScopeError::Absolute);
    }
    let mut parts = Vec::new();
    for part in scope.split(|unit| is_separator(*unit)) {
        match part {
            [] | [DOT] => {}
            [DOT, DOT] => {
                if parts.pop().is_none() {
                    return Err(WriteScopeError::EscapesWorkspace);
                }
            }
            _ => parts.push(part),
        }
    }
    let Some((first, rest)) = parts.split_first() else {
        return Err(WriteScopeError::WholeWorkspace);
    };
    let mut normalized = first.to_vec();
    for part in rest {
        normalized.push(SLASH);
        normalized.extend_from_slice(part);
    }
    Ok(normalized)
}

fn is_separator(code: u16) -> bool {
    code == SLASH || code == BACKSLASH
}

fn has_drive_prefix(scope: &[u16]) -> bool {
    let [first, second, ..] = scope else { return false };
    let Ok(letter) = u8::try_from(*first) else {
        return false;
    };
    letter.is_ascii_alphabetic() && *second == u16::from(b':')
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct InvalidWriteScopes;

impl core::fmt::Display for InvalidWriteScopes {
    fn fmt(&self, formatter: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        formatter.write_str("invalid managed worker write scopes")
    }
}

impl core::error::Error for InvalidWriteScopes {}

/// Return overlapping requested scopes in request order. Each packed path uses
/// one length word followed by exactly that many UTF-16 code units.
pub fn conflicting_write_scopes(requested: &[u32], existing: &[u32]) -> Result<Vec<u32>, InvalidWriteScopes> {
    let requested = scope_paths(requested)?;
    let existing = scope_paths(existing)?;
    let mut conflicts = Vec::new();
    for (index, scope) in requested.into_iter().enumerate() {
        if existing.iter().any(|other| overlap(scope, other)) {
            conflicts.push(u32::try_from(index).map_err(|_| InvalidWriteScopes)?);
        }
    }
    Ok(conflicts)
}

fn scope_paths(mut packed: &[u32]) -> Result<Vec<&[u32]>, InvalidWriteScopes> {
    let mut paths = Vec::new();
    while let Some((&length, rest)) = packed.split_first() {
        let length = usize::try_from(length).map_err(|_| InvalidWriteScopes)?;
        let (path, remaining) = rest.split_at_checked(length).ok_or(InvalidWriteScopes)?;
        paths.push(path);
        packed = remaining;
    }
    Ok(paths)
}

fn overlap(left: &[u32], right: &[u32]) -> bool {
    left == right || has_component_prefix(left, right) || has_component_prefix(right, left)
}

fn has_component_prefix(path: &[u32], prefix: &[u32]) -> bool {
    path.starts_with(prefix) && path.get(prefix.len()) == Some(&u32::from(SLASH))
}

/// Flags for worker admission, dependency readiness, and release candidates.
#[must_use]
pub fn managed_worker_state(status: u32) -> u32 {
    const ACTIVE: u32 = 1;
    const SETTLED: u32 = 2;
    const PENDING: u32 = 4;
    match status {
        0 => ACTIVE | PENDING,
        1 => ACTIVE,
        2..=4 => SETTLED,
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::{WriteScopeError, conflicting_write_scopes, managed_worker_state, normalize_write_scope};

    fn packed(paths: &[&str]) -> Vec<u32> {
        let mut result = Vec::new();
        for path in paths {
            result.push(u32::try_from(path.encode_utf16().count()).unwrap_or(0));
            result.extend(path.encode_utf16().map(u32::from));
        }
        result
    }

    #[test]
    fn recognizes_only_exact_component_overlap_and_keeps_order() {
        let request = packed(&["app", "apple", "app/c", "app/d/e", "uni/界"]);
        let existing = packed(&["app/c/test", "app/d", "uni"]);
        assert_eq!(conflicting_write_scopes(&request, &existing), Ok(vec![0, 2, 3, 4]));
        assert!(conflicting_write_scopes(&[3, 0], &existing).is_err());
    }

    #[test]
    fn keeps_utf16_units_and_rejects_escaped_scope_paths() {
        let raw = [u16::from(b'a'), u16::from(b'\\'), 0xD800];
        assert_eq!(
            normalize_write_scope(&raw),
            Ok(vec![u16::from(b'a'), u16::from(b'/'), 0xD800])
        );
        let cases = [
            ("./a\\b/../c/", Ok("a/c".encode_utf16().collect())),
            ("c:scope", Err(WriteScopeError::Absolute)),
            ("a/../../a", Err(WriteScopeError::EscapesWorkspace)),
            ("a/..", Err(WriteScopeError::WholeWorkspace)),
        ];
        for (text, expected) in cases {
            assert_eq!(
                normalize_write_scope(&text.encode_utf16().collect::<Vec<_>>()),
                expected
            );
        }
    }

    #[test]
    fn failed_and_closed_dependencies_settle_like_completed() {
        assert_eq!(managed_worker_state(0), 5);
        assert_eq!(managed_worker_state(1), 1);
        for status in 2..=4 {
            assert_eq!(managed_worker_state(status), 2);
        }
    }
}
