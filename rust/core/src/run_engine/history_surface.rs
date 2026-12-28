//! Index the model-visible projection. Durable sequence numbers never change.
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(transparent)]
pub(super) struct Sequence(u32);

impl Sequence {
    pub(super) fn checked(value: u32) -> Result<Self, Fault> {
        if value == 0 {
            return Err(Fault::InvalidSequence);
        }
        Ok(Self(value))
    }

    pub(super) const fn value(self) -> u32 {
        self.0
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(untagged)]
pub(super) enum Operation {
    Append(Append),
    Replace(Replacement),
}

impl Operation {
    /// The one message that this operation replaces.
    pub(super) fn rewrites(&self) -> Option<Sequence> {
        match self {
            Self::Append(_) => None,
            Self::Replace(replacement) => replacement.singleton_target(),
        }
    }
}

impl Default for Operation {
    fn default() -> Self {
        Self::Append(Append::Append)
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Append {
    Append,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Replacement {
    pub(super) op: Replace,
    pub(super) from: Sequence,
    pub(super) to: Sequence,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) targets: Option<Vec<Sequence>>,
}

impl Replacement {
    pub(super) fn single(target: Sequence) -> Self {
        Self {
            op: Replace::Replace,
            from: target,
            to: target,
            targets: None,
        }
    }

    pub(super) fn singleton_target(&self) -> Option<Sequence> {
        match self.targets.as_deref() {
            Some([target]) => Some(*target),
            None if self.from == self.to => Some(self.from),
            _ => None,
        }
    }

    pub(super) fn explicit(targets: Vec<Sequence>) -> Result<Self, Fault> {
        let from = targets.iter().min().copied().ok_or(Fault::NoTargets)?;
        let to = targets.iter().max().copied().ok_or(Fault::NoTargets)?;
        Ok(Self {
            op: Replace::Replace,
            from,
            to,
            targets: Some(targets),
        })
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Replace {
    Replace,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Fault {
    InvalidSequence,
    NoTargets,
    UnknownTarget(Sequence),
    DuplicateTarget(Sequence),
}

#[derive(Clone, Default)]
pub(super) struct Surface {
    slots: Vec<Option<Sequence>>,
    active: BTreeMap<Sequence, usize>,
}

impl Surface {
    pub(super) fn apply(&mut self, sequence: Sequence, operation: &Operation) -> Result<(), Fault> {
        match operation {
            Operation::Append(Append::Append) => {
                self.append(sequence);
                Ok(())
            }
            Operation::Replace(replacement) => self.replace(sequence, replacement),
        }
    }

    fn append(&mut self, sequence: Sequence) {
        self.active.insert(sequence, self.slots.len());
        self.slots.push(Some(sequence));
    }

    pub(super) fn replace(&mut self, sequence: Sequence, replacement: &Replacement) -> Result<(), Fault> {
        let targets = self.targets(replacement)?;
        let at = targets
            .iter()
            .map(|(_, position)| *position)
            .min()
            .ok_or(Fault::NoTargets)?;
        if targets.iter().any(|(_, position)| self.slots.get(*position).is_none()) {
            return Err(Fault::InvalidSequence);
        }
        for (target, position) in targets {
            self.active.remove(&target);
            if let Some(slot) = self.slots.get_mut(position) {
                *slot = None;
            }
        }
        if let Some(slot) = self.slots.get_mut(at) {
            *slot = Some(sequence);
        }
        self.active.insert(sequence, at);
        Ok(())
    }

    fn targets(&self, replacement: &Replacement) -> Result<Vec<(Sequence, usize)>, Fault> {
        let Replacement { from, to, targets, .. } = replacement;
        if from > to {
            return Err(Fault::NoTargets);
        }
        if let Some(targets) = targets {
            let mut seen = BTreeSet::new();
            return targets
                .iter()
                .map(|&target| self.exact_target(target, *from..=*to, &mut seen))
                .collect();
        }
        Ok(self
            .active
            .range(*from..=*to)
            .map(|(&id, &position)| (id, position))
            .collect())
    }

    fn exact_target(
        &self,
        target: Sequence,
        range: std::ops::RangeInclusive<Sequence>,
        seen: &mut BTreeSet<Sequence>,
    ) -> Result<(Sequence, usize), Fault> {
        if !range.contains(&target) {
            return Err(Fault::UnknownTarget(target));
        }
        if !seen.insert(target) {
            return Err(Fault::DuplicateTarget(target));
        }
        self.active
            .get(&target)
            .map(|&position| (target, position))
            .ok_or(Fault::UnknownTarget(target))
    }

    pub(super) fn sequences(&self) -> impl DoubleEndedIterator<Item = Sequence> + '_ {
        self.slots.iter().copied().flatten()
    }
}

#[cfg(test)]
mod tests {
    use super::{Fault, Replace, Replacement, Sequence, Surface};

    #[test]
    fn replacing_noncontiguous_targets_keeps_the_first_surface_position() -> Result<(), Fault> {
        let mut surface = Surface::default();
        for seq in 1..=5 {
            surface.append(Sequence::checked(seq)?);
        }
        let replace = Replacement {
            op: Replace::Replace,
            from: Sequence(1),
            to: Sequence(4),
            targets: Some(vec![Sequence(4), Sequence(1)]),
        };
        surface.replace(Sequence(6), &replace)?;
        assert_eq!(
            surface.sequences().map(Sequence::value).collect::<Vec<_>>(),
            [6, 2, 3, 5]
        );
        assert_eq!(
            surface.replace(Sequence(7), &replace),
            Err(Fault::UnknownTarget(Sequence(4)))
        );
        assert_eq!(
            surface.sequences().map(Sequence::value).collect::<Vec<_>>(),
            [6, 2, 3, 5]
        );
        Ok(())
    }
}
