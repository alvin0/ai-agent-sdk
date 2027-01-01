//! Entries cache only metadata. Equality of a plugin revision ignores changes
//! to its display text, but legacy candidates do not have a revision token.
use super::{Entry, Handle};
use crate::skill::revision::{Reference, RevisionSource, Version};
use serde_json::Value;
use std::sync::Arc;

pub(super) fn same(left: Option<&Arc<Entry>>, right: Option<&Arc<Entry>>) -> bool {
    let (Some(left), Some(right)) = (left, right) else {
        return false;
    };
    if Arc::ptr_eq(left, right) {
        return true;
    }
    let pair = if left.source != right.source {
        Version::OtherOwner
    } else {
        match (&left.handle, &right.handle) {
            (Handle::Direct(a), Handle::Direct(b)) => Version::Direct(Arc::ptr_eq(a, b)),
            (Handle::Reference(a), Handle::Reference(b)) => Version::Plugin {
                reference: Reference {
                    id: a.id == b.id,
                    provider: a.provider == b.provider,
                    source: a.source == b.source,
                    revision: a.catalog_revision == b.catalog_revision,
                },
                locator: (a.locator.as_ref(), b.locator.as_ref()),
            },
            (Handle::Candidate(a), Handle::Candidate(b)) => Version::Legacy {
                summary: a.summary == b.summary,
                candidate: RevisionSource {
                    path: a.path == b.path,
                    locator: (a.locator.as_ref(), b.locator.as_ref()),
                    metadata: (&a.metadata, &b.metadata),
                },
            },
            _ => Version::OtherOwner,
        }
    };
    pair.unchanged(
        |pair| Ok::<_, std::convert::Infallible>(equal(pair.0, pair.1)),
        |(a, b)| {
            Ok({
                match (a, b) {
                    (Some(a), Some(b)) => equal(Some(&serde_json::json!(a)), Some(&serde_json::json!(b))),
                    _ => a.is_none() && b.is_none(),
                }
            })
        },
    )
    .unwrap_or(false)
}

fn equal(left: Option<&Value>, right: Option<&Value>) -> bool {
    let (Some(a), Some(b)) = (left, right) else {
        return left.is_none() && right.is_none();
    };
    crate::skill::revision::traverse((a, b), relation).unwrap_or(false)
}

fn relation<'a>(
    (left, right): (&'a Value, &'a Value),
    allow: bool,
) -> Result<crate::skill::revision::Relation<(&'a Value, &'a Value)>, ()> {
    use crate::skill::revision::Relation;
    let same = match (left, right) {
        (Value::Array(a), Value::Array(b)) if allow && a.len() == b.len() => {
            return Ok(Relation::Children(a.iter().zip(b).collect()));
        }
        (Value::Object(a), Value::Object(b)) if allow && a.len() == b.len() => {
            let mut pairs = Vec::new();
            for (key, value) in a {
                let other = b.get(key).ok_or(())?;
                pairs.push((value, other));
            }
            return Ok(Relation::Children(pairs));
        }
        (Value::Number(a), Value::Number(b)) => a.as_f64().map(f64::to_bits) == b.as_f64().map(f64::to_bits),
        (Value::Array(_) | Value::Object(_), _) => false,
        _ => left == right,
    };
    Ok(if same { Relation::Equal } else { Relation::Different })
}
