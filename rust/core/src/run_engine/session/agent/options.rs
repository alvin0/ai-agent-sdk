//! Session options are resolved before opening resources. Missing options inherit.
use super::Limits;

/// Choice of task memory for the new session.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum MemorySelection {
    Disabled,
    Definition,
    Session,
}

impl MemorySelection {
    pub(crate) const fn select(setting: Option<bool>) -> Self {
        match setting {
            Some(false) => Self::Disabled,
            Some(true) => Self::Session,
            None => Self::Definition,
        }
    }

    pub(super) fn enabled(self, default: Option<bool>) -> Option<bool> {
        match self {
            Self::Disabled => Some(false),
            Self::Session => Some(true),
            Self::Definition => default,
        }
    }
}

/// Work limits override the definition. All other limits are applied to the new session.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum WorkLimit {
    Steps,
    ToolCalls,
}

impl WorkLimit {
    pub(crate) const ORDER: [Self; 2] = [Self::Steps, Self::ToolCalls];

    fn field(self, limits: &mut Limits) -> &mut Option<u32> {
        match self {
            Self::Steps => &mut limits.steps,
            Self::ToolCalls => &mut limits.tool_calls,
        }
    }
}

impl Limits {
    pub(super) fn resolve(mut self, mut defaults: Self) -> Self {
        for limit in WorkLimit::ORDER {
            if let Some(value) = limit.field(&mut self).take() {
                *limit.field(&mut defaults) = Some(value);
            }
        }
        Self {
            parallel: self.parallel.or(defaults.parallel),
            total_tokens: self.total_tokens.or(defaults.total_tokens),
            model_timeout: self.model_timeout.or(defaults.model_timeout),
            model_idle: self.model_idle.or(defaults.model_idle),
            timeout: self.timeout.or(defaults.timeout),
            ..defaults
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn options_only_override_present_values() {
        let defaults = Limits {
            steps: Some(3),
            tool_calls: Some(4),
            parallel: Some(5),
            ..Limits::default()
        };
        let chosen = Limits {
            steps: Some(1),
            ..Limits::default()
        }
        .resolve(defaults);
        assert_eq!(
            (chosen.steps, chosen.tool_calls, chosen.parallel),
            (Some(1), Some(4), Some(5))
        );
        assert_eq!(MemorySelection::select(None).enabled(Some(false)), Some(false));
        assert_eq!(MemorySelection::select(Some(false)).enabled(Some(true)), Some(false));
    }
}
