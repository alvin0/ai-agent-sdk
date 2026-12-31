//! Session-side narrowing of one code-mode grant.
use super::Selector;
use crate::{
    agent_mode::control_names::is_top_level_control, code_mode::CodeModeLimits, run_engine::agent::Error,
    tool::grant::access,
};
pub use access::ProgramExposure;

/// A named child or a complete catalog source. Only named tools are included by default by explicit grants.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ProgramSelector {
    /// Grant one tool by its public name.
    Tool(String),
    /// Select the tools currently belonging to this source, in catalog order.
    Source(String),
}

impl ProgramSelector {
    /// Select the named source. Names are checked at session creation.
    pub fn source(id: impl Into<String>) -> Self {
        Self::Source(id.into())
    }

    pub(super) fn admit(&self) -> Result<(), Error> {
        match self {
            Self::Tool(name) if name.is_empty() => Err(Error::config("Expected a non-empty tool name")),
            Self::Tool(name) if is_top_level_control(name) => {
                Err(Error::config(format!("Cannot grant top-level control {name}")))
            }
            Self::Source(id) => crate::leaf::capability_data::bounded_text(Some(id), f64::from(access::SOURCE_BYTES))
                .map(|_| ())
                .map_err(|_| Error::config("Invalid bounded composition text")),
            _ => Ok(()),
        }
    }

    pub(super) fn narrows(&self, allowed: &[Self]) -> bool {
        allowed.iter().any(|base| match base {
            Self::Tool(_) => base == self,
            Self::Source(_) => access::narrows_source(matches!(self, Self::Tool(_)), base == self),
        })
    }
}

impl From<&str> for ProgramSelector {
    fn from(name: &str) -> Self {
        Self::Tool(name.into())
    }
}

impl From<String> for ProgramSelector {
    fn from(name: String) -> Self {
        Self::Tool(name)
    }
}

impl From<&ProgramSelector> for Selector {
    fn from(selector: &ProgramSelector) -> Self {
        match selector {
            ProgramSelector::Tool(name) => Self::Tool { name: name.clone() },
            ProgramSelector::Source(id) => Self::Source {
                id: id.clone(),
                explicit: true,
            },
        }
    }
}

/// Optional restrictions for a single session. Omitted options inherit the agent's original grant.
/// Sessions can disable a configured program but cannot create one or increase its authority.
#[derive(Clone, Debug, Default)]
pub struct ProgramScope {
    pub(super) disabled: bool,
    pub(super) allow: Option<Vec<ProgramSelector>>,
    pub(super) maximum: Option<u16>,
    pub(super) exposure: Option<ProgramExposure>,
    wall_ms: Option<u32>,
    cpu_ms: Option<u32>,
    memory_bytes: Option<u64>,
    max_source_bytes: Option<u64>,
    max_log_bytes: Option<u64>,
    max_result_bytes: Option<u64>,
}

impl ProgramScope {
    /// Omit the code-mode tool entirely and restore normal model visibility.
    pub fn disabled() -> Self {
        Self {
            disabled: true,
            ..Self::default()
        }
    }

    /// Restrict the grant to named children or sources. An empty selection permits no calls.
    pub fn allow(mut self, entries: impl IntoIterator<Item = impl Into<ProgramSelector>>) -> Self {
        self.allow = Some(entries.into_iter().map(Into::into).collect());
        self
    }

    /// Limit the children per invocation. Inherits the configured cap by default.
    pub fn max_calls(mut self, maximum: u16) -> Self {
        self.maximum = Some(maximum);
        self
    }

    /// Limit direct model visibility. Cannot re-expose hidden tools.
    pub fn exposure(mut self, exposure: ProgramExposure) -> Self {
        self.exposure = Some(exposure);
        self
    }

    /// Hide all selected children from the model. Inherited restrictions remain in effect.
    pub fn code_only(self) -> Self {
        self.exposure(ProgramExposure::CodeOnly)
    }

    /// Override the execution time bound, in milliseconds. Defaults to the agent's bound.
    pub fn wall_ms(mut self, value: u32) -> Self {
        self.wall_ms = Some(value);
        self
    }

    /// Override the guest CPU time, in milliseconds. Defaults to the agent's bound.
    pub fn cpu_ms(mut self, value: u32) -> Self {
        self.cpu_ms = Some(value);
        self
    }

    /// Override guest heap size. Defaults to the agent's bound.
    pub fn memory_bytes(mut self, value: u64) -> Self {
        self.memory_bytes = Some(value);
        self
    }

    /// Limit the UTF-8 length of submitted code. Defaults to the agent's bound.
    pub fn max_source_bytes(mut self, value: u64) -> Self {
        self.max_source_bytes = Some(value);
        self
    }

    /// Limit the log payload. Defaults to the agent's bound.
    pub fn max_log_bytes(mut self, value: u64) -> Self {
        self.max_log_bytes = Some(value);
        self
    }

    /// Limit the JSON result length. Defaults to the agent's bound.
    pub fn max_result_bytes(mut self, value: u64) -> Self {
        self.max_result_bytes = Some(value);
        self
    }

    pub(super) fn limits(&self, base: CodeModeLimits) -> Result<CodeModeLimits, Error> {
        let mut effective = base;
        effective.wall_ms = narrow(base.wall_ms, self.wall_ms, "wallMs")?;
        effective.cpu_ms = narrow(base.cpu_ms, self.cpu_ms, "cpuMs")?;
        effective.memory_bytes = narrow(base.memory_bytes, self.memory_bytes, "memoryBytes")?;
        effective.max_source_bytes = narrow(base.max_source_bytes, self.max_source_bytes, "maxSourceBytes")?;
        effective.max_log_bytes = narrow(base.max_log_bytes, self.max_log_bytes, "maxLogBytes")?;
        effective.max_result_bytes = narrow(base.max_result_bytes, self.max_result_bytes, "maxResultBytes")?;
        effective.check().map_err(|e| Error::config(e.message))?;
        Ok(effective)
    }
}

fn narrow<T: Copy + Ord>(base: T, requested: Option<T>, field: &str) -> Result<T, Error> {
    match requested {
        Some(value) if !access::within(Some(base), value) => {
            Err(Error::config(format!("{}{field}", access::WIDER_LIMIT)))
        }
        _ => Ok(requested.unwrap_or(base)),
    }
}
