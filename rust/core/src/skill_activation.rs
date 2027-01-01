//! Activation and restore decisions for host-owned skill definitions.

pub(crate) const COMPARISON_OBJECT_LIMIT: usize = 2_048;
const ARRAY_TAG: f64 = 4.0;
const OBJECT_TAG: f64 = 5.0;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u32)]
pub enum ActivationTransition {
    Unavailable = 0,
    Changed = 1,
    Activate = 2,
}

/// An asynchronous load may have raced another catalog discovery.
pub const fn skill_activation_transition(loaded: bool, revision_matches: bool) -> ActivationTransition {
    if !loaded {
        ActivationTransition::Unavailable
    } else if !revision_matches {
        ActivationTransition::Changed
    } else {
        ActivationTransition::Activate
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u32)]
pub enum SkillRestoreDecision {
    Unavailable = 0,
    OwnerChanged = 1,
    ResourceChanged = 2,
    Restore = 3,
}

/// Restoration rejects absent definitions, changed owners and moved resource
/// roots in that order. The host reads metadata at its original effect boundary.
pub const fn skill_restore_decision(
    available: bool,
    owner_matches: bool,
    resource_matches: bool,
) -> SkillRestoreDecision {
    if !available {
        SkillRestoreDecision::Unavailable
    } else if !owner_matches {
        SkillRestoreDecision::OwnerChanged
    } else if !resource_matches {
        SkillRestoreDecision::ResourceChanged
    } else {
        SkillRestoreDecision::Restore
    }
}

/// Compare two captured locator programs containing tag/value pairs. String and
/// sorted record-key tokens are interned by the host using JavaScript equality.
/// Each captured tree is detached. Host identity shortcuts and exotic legacy
/// revision objects are handled before entering this canonical path.
pub fn skill_locator_revisions_equal(words: &[f64], split: usize) -> bool {
    let Some((left, right)) = words.split_at_checked(split) else {
        return false;
    };
    if left.is_empty() || left.len() != right.len() {
        return false;
    }
    let (left, missing) = left.as_chunks::<2>();
    let (right, _) = right.as_chunks::<2>();
    if !missing.is_empty() {
        return false;
    }
    let mut objects = 0;
    for (&[left_tag, left_value], &[right_tag, right_value]) in left.iter().zip(right) {
        if left_tag != right_tag || left_value.to_bits() != right_value.to_bits() {
            return false;
        }
        if left_tag == ARRAY_TAG || left_tag == OBJECT_TAG {
            objects += 1;
            if objects > COMPARISON_OBJECT_LIMIT {
                return false;
            }
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_stale_activation_and_classifies_restore_failure_precedence() {
        assert_eq!(
            skill_activation_transition(false, false),
            ActivationTransition::Unavailable
        );
        assert_eq!(skill_activation_transition(true, false), ActivationTransition::Changed);
        assert_eq!(skill_activation_transition(true, true), ActivationTransition::Activate);
        assert_eq!(
            skill_restore_decision(false, false, false),
            SkillRestoreDecision::Unavailable
        );
        assert_eq!(
            skill_restore_decision(true, false, false),
            SkillRestoreDecision::OwnerChanged
        );
        assert_eq!(
            skill_restore_decision(true, true, false),
            SkillRestoreDecision::ResourceChanged
        );
        assert_eq!(skill_restore_decision(true, true, true), SkillRestoreDecision::Restore);
    }

    #[test]
    fn observes_signed_zero_and_preserves_the_object_pair_limit() {
        assert!(skill_locator_revisions_equal(
            &[5.0, 1.0, 6.0, 2.0, 3.0, 7.0, 5.0, 1.0, 6.0, 2.0, 3.0, 7.0],
            6
        ));
        assert!(!skill_locator_revisions_equal(
            &[4.0, 1.0, 2.0, -0.0, 4.0, 1.0, 2.0, 0.0],
            4
        ));
        for (count, expected) in [(2_048, true), (2_049, false)] {
            let row = [4.0, 0.0].repeat(count);
            let words = [row.as_slice(), row.as_slice()].concat();
            assert_eq!(skill_locator_revisions_equal(&words, row.len()), expected);
        }
    }
}
