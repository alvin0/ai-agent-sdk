//! Refine a reservation against the session's live observer and replacement profile.
//! Slot values remain opaque and fallback reads stay lazy.
pub(crate) enum Delivery {
    Direct,
    Session,
    Forward,
}

impl Delivery {
    pub(crate) fn fallback(owned: bool, session: bool) -> bool {
        owned && session
    }

    pub(crate) fn resolve<E>(event: bool, fallback: impl FnOnce() -> Result<bool, E>) -> Result<Self, E> {
        Ok(if event {
            Self::Forward
        } else if fallback()? {
            Self::Session
        } else {
            Self::Direct
        })
    }
}

pub(crate) struct Prompt<T> {
    pub(crate) instructions: T,
    pub(crate) skills: bool,
}

impl<T> Prompt<T> {
    pub(crate) fn resolve<E>(
        prompt: Option<T>,
        instructions: impl FnOnce() -> Result<T, E>,
        domain: impl FnOnce() -> Result<Option<bool>, E>,
    ) -> Result<Self, E> {
        let instructions = match prompt {
            Some(value) => value,
            None => instructions()?,
        };
        Ok(Self {
            instructions,
            skills: domain()?.unwrap_or(true),
        })
    }
}

/// A new profile may install trailing tools after a callable-only launch was reserved.
pub(crate) enum Projection {
    Callable,
    Surface,
}

impl Projection {
    pub(crate) fn resolve<E>(
        admitted: bool,
        callable: impl FnOnce() -> Result<bool, E>,
        trailing: impl FnOnce() -> Result<bool, E>,
    ) -> Result<Self, E> {
        Ok(if admitted && callable()? && !trailing()? {
            Self::Callable
        } else {
            Self::Surface
        })
    }
}

/// An explicit tool supplied with the call shadows a managed tool with the same name.
pub(crate) fn control<T, E>(caller: Option<T>, managed: impl FnOnce() -> Result<T, E>) -> Result<T, E> {
    match caller {
        Some(value) => Ok(value),
        None => managed(),
    }
}

/// Roles inherit the configured code-mode provider and narrow its children.
/// Ordinary program grants belong to the session that issued them.
pub(crate) fn inherited_program(restricted: bool, provider: bool) -> bool {
    !restricted || provider
}

/// Named children are intersected with the admitted tools. Source selectors
/// already resolve over that catalog and keep their original constraints.
pub(crate) fn role_children<T>(
    children: &mut Vec<T>,
    name: impl Fn(&T) -> Option<&str>,
    allowed: impl Fn(&str) -> bool,
) {
    children.retain(|child| name(child).is_none_or(&allowed));
}

/// The provider's own tool is registered after the role's tools and controls.
pub(crate) fn append_provider<T, E>(
    catalog: &mut [T],
    provider: Option<&str>,
    mut matches: impl FnMut(&T, &str) -> Result<bool, E>,
) -> Result<(), E> {
    let Some(provider) = provider else { return Ok(()) };
    for (index, item) in catalog.iter().enumerate() {
        if matches(item, provider)? {
            if let Some(tail) = catalog.get_mut(index..) {
                tail.rotate_left(1);
            }
            break;
        }
    }
    Ok(())
}
