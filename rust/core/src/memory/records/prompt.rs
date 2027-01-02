//! Facts that select task notes and their projection into the model prompt.

pub(crate) const ORIGINAL: &str = "original-objective";
pub(crate) const VERSION: u8 = 1;

pub(crate) fn declares_objective<E>(id: Option<&str>, kind: impl FnOnce() -> Result<bool, E>) -> Result<bool, E> {
    Ok(id == Some(ORIGINAL) && kind()?)
}

pub(crate) fn user_prompt<E>(
    user_event: bool,
    role: impl FnOnce() -> Result<bool, E>,
    author: impl FnOnce() -> Result<bool, E>,
) -> Result<bool, E> {
    Ok(user_event && role()? && author()?)
}

pub(crate) enum Rewrite {
    Single,
    Range,
    None,
}

impl Rewrite {
    pub(crate) fn target<E>(
        append: bool,
        targets: impl FnOnce() -> Result<Option<bool>, E>,
        singleton: impl FnOnce() -> Result<bool, E>,
    ) -> Result<Self, E> {
        if append {
            return Ok(Self::None);
        }
        Ok(match targets()? {
            Some(true) => Self::Single,
            None if singleton()? => Self::Range,
            _ => Self::None,
        })
    }
}

pub(crate) enum Settlement {
    Disabled,
    Loaded,
    Other,
}

impl Settlement {
    pub(crate) fn completion(&self) -> &'static str {
        match self {
            Self::Disabled => "disabled",
            Self::Loaded | Self::Other => "success",
        }
    }

    pub(crate) fn select(load: bool, status: Option<&str>) -> Self {
        match status {
            Some("disabled") => Self::Disabled,
            Some("success" | "loaded" | "not-found") if load => Self::Loaded,
            _ => Self::Other,
        }
    }
}

pub(crate) fn producer(empty: bool) -> Option<&'static str> {
    (!empty).then_some("agent-task-memory")
}
