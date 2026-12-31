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
