//! Revision policy. Direct entries require identity. A plugin supplies a version,
//! whereas a legacy source needs a complete comparison of its public summary
//! and the opaque locator and metadata.
use crate::{
    io::bridge::{PolicyEffect, PolicyResult, policy_fault},
    skill_activation::COMPARISON_OBJECT_LIMIT,
};
use serde_json::{Value, json};

pub(crate) enum Version<L, M> {
    Direct(bool),
    OtherOwner,
    Plugin {
        reference: Reference,
        locator: L,
    },
    Legacy {
        summary: bool,
        candidate: RevisionSource<L, M>,
    },
}

pub(crate) struct Reference {
    pub(crate) id: bool,
    pub(crate) provider: bool,
    pub(crate) source: bool,
    pub(crate) revision: bool,
}

pub(crate) struct RevisionSource<L, M> {
    pub(crate) path: bool,
    pub(crate) locator: L,
    pub(crate) metadata: M,
}

impl<L, M> Version<L, M> {
    pub(crate) fn unchanged<E>(
        self,
        compare: impl FnOnce(L) -> Result<bool, E>,
        metadata: impl FnOnce(M) -> Result<bool, E>,
    ) -> Result<bool, E> {
        Ok(match self {
            Self::Direct(same) => same,
            Self::OtherOwner => false,
            Self::Plugin { reference: r, locator } => r.id && r.source && r.provider && r.revision && compare(locator)?,
            Self::Legacy { summary, candidate } => {
                summary && candidate.path && compare(candidate.locator)? && metadata(candidate.metadata)?
            }
        })
    }
}

pub(super) enum Relation<T> {
    Equal,
    Different,
    Children(Vec<T>),
}

pub(super) fn traverse<T, E>(root: T, mut visit: impl FnMut(T, bool) -> Result<Relation<T>, E>) -> Result<bool, E> {
    let mut pending = vec![root];
    let mut visited = 0;
    while let Some(pair) = pending.pop() {
        match visit(pair, visited < COMPARISON_OBJECT_LIMIT)? {
            Relation::Equal => continue,
            Relation::Different => return Ok(false),
            Relation::Children(items) => {
                visited += 1;
                pending.extend(items);
            }
        }
    }
    Ok(true)
}

pub(super) fn equal(host: &mut PolicyEffect<'_>) -> PolicyResult {
    traverse(0u64, |pair, allow| match host("compare", json!(pair))?.as_str() {
        Some("equal") => Ok(Relation::Equal),
        Some("different") => Ok(Relation::Different),
        Some("object") if !allow => Ok(Relation::Different),
        Some("object") => {
            let children = host("children", json!(pair))?;
            let Some(children) = children.as_array() else {
                return Ok(Relation::Different);
            };
            Ok(Relation::Children(children.iter().filter_map(Value::as_u64).collect()))
        }
        _ => Err(policy_fault("TypeError", "Invalid skill revision pair")),
    })
    .map(Value::Bool)
}
