//! Resolve the worker's source and grants before invoking application callbacks.
#[derive(Clone, Copy, Eq, PartialEq)]
pub(crate) enum Source {
    Factory,
    Template,
    Lead,
}

impl Source {
    pub(crate) fn select(factory: bool, template: bool) -> Self {
        match (factory, template) {
            (true, _) => Self::Factory,
            (false, true) => Self::Template,
            (false, false) => Self::Lead,
        }
    }
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub(crate) enum Access {
    Own,
    Inherit,
    Strip,
}

/// Explicit worker tools always replace inherited tools, even when the selection is empty.
pub(crate) fn access(own: bool, tools: bool, inherit: Option<bool>) -> Access {
    match (own || tools, inherit) {
        (true, _) => Access::Own,
        (false, Some(false)) => Access::Strip,
        (false, _) => Access::Inherit,
    }
}

/// Select the last implementation of each name in first occurrence order.
/// The caller supplies identity comparison so handles need not be converted to strings.
pub fn worker_tools<K, T>(tools: impl IntoIterator<Item = (K, T)>, same: impl Fn(&K, &K) -> bool) -> Vec<T> {
    let mut kept: Vec<(K, T)> = Vec::new();
    for (name, tool) in tools {
        match kept.iter_mut().find(|(known, _)| same(known, &name)) {
            Some(row) => row.1 = tool,
            None => kept.push((name, tool)),
        }
    }
    kept.into_iter().map(|(_, tool)| tool).collect()
}

pub(crate) struct Coordination {
    pub(crate) manual: bool,
    pub(crate) protected: bool,
}

pub(crate) fn coordination(auto: Option<bool>, cancel: Option<bool>) -> Coordination {
    Coordination {
        manual: auto == Some(false),
        protected: cancel == Some(false),
    }
}
