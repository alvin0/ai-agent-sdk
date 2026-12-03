use std::cmp::Ordering;
use std::collections::HashSet;
use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InvalidCatalogPlan;

impl fmt::Display for InvalidCatalogPlan {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("invalid MCP catalog plan")
    }
}

impl std::error::Error for InvalidCatalogPlan {}

/// Select positions in source order, preserving duplicate registrations for host validation.
/// A missing allowlist differs from an explicitly empty allowlist.
pub fn catalog_plan(words: &[u32]) -> Result<Vec<u32>, InvalidCatalogPlan> {
    let Some((&allow_count, rest)) = words.split_first() else {
        return Err(InvalidCatalogPlan);
    };
    let Some((&deny_count, rest)) = rest.split_first() else {
        return Err(InvalidCatalogPlan);
    };
    let restricted = allow_count != u32::MAX;
    let allow_count = if restricted { allow_count } else { 0 };
    let allow_count = usize::try_from(allow_count).map_err(|_| InvalidCatalogPlan)?;
    let deny_count = usize::try_from(deny_count).map_err(|_| InvalidCatalogPlan)?;
    let (allow, rest) = rest.split_at_checked(allow_count).ok_or(InvalidCatalogPlan)?;
    let (deny, tools) = rest.split_at_checked(deny_count).ok_or(InvalidCatalogPlan)?;
    let allow: HashSet<_> = allow.iter().collect();
    let deny: HashSet<_> = deny.iter().collect();
    tools
        .iter()
        .enumerate()
        .filter(|(_, id)| (!restricted || allow.contains(id)) && !deny.contains(id))
        .map(|(index, _)| u32::try_from(index).map_err(|_| InvalidCatalogPlan))
        .collect()
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ReconnectPlan {
    Ignore,
    Disabled,
    Exhausted,
    Schedule(f64),
}

impl ReconnectPlan {
    pub fn code(self) -> f64 {
        match self {
            Self::Ignore => -1.0,
            Self::Disabled => -2.0,
            Self::Exhausted => -3.0,
            Self::Schedule(delay) => delay,
        }
    }
}

/// Owns admission of asynchronous catalog results and scheduling policy across client generations.
#[derive(Debug)]
pub struct McpPolicy {
    enabled: bool,
    initial_delay_ms: f64,
    max_delay_ms: f64,
    max_attempts: f64,
    generation: f64,
    active: bool,
    closed: bool,
    attempts: f64,
    connected_at: Option<f64>,
}

impl McpPolicy {
    pub fn new(enabled: bool, initial_delay_ms: f64, max_delay_ms: f64, max_attempts: f64) -> Self {
        Self {
            enabled,
            initial_delay_ms,
            max_delay_ms,
            max_attempts,
            generation: 0.0,
            active: false,
            closed: false,
            attempts: 0.0,
            connected_at: None,
        }
    }

    pub fn set_generation(&mut self, active: bool) -> f64 {
        self.active = active;
        if active {
            self.generation += 1.0;
            return self.generation;
        }
        0.0
    }

    pub fn accepts_generation(&self, token: f64) -> bool {
        !self.closed && self.active && token.partial_cmp(&self.generation) == Some(Ordering::Equal)
    }

    pub fn close(&mut self) {
        self.closed = true;
    }

    pub fn mark_connected(&mut self, at: f64) {
        self.connected_at = Some(at);
    }

    pub fn reconnect_attempts(&self) -> f64 {
        self.attempts
    }

    pub fn reconnect_needs_time(&self, timer_pending: bool) -> bool {
        !self.closed && !timer_pending && self.enabled && self.connected_at.is_some()
    }

    pub fn plan_reconnect(&mut self, timer_pending: bool, now: f64) -> ReconnectPlan {
        if self.closed || timer_pending {
            return ReconnectPlan::Ignore;
        }
        if !self.enabled {
            return ReconnectPlan::Disabled;
        }
        if self.connected_at.take().is_some_and(|at| now - at >= self.max_delay_ms) {
            self.attempts = 0.0;
        }
        self.attempts += 1.0;
        if self.attempts > self.max_attempts {
            return ReconnectPlan::Exhausted;
        }
        let delay = self.initial_delay_ms * (self.attempts - 1.0).exp2();
        ReconnectPlan::Schedule(self.max_delay_ms.min(delay))
    }
}

#[cfg(test)]
mod tests {
    use super::{InvalidCatalogPlan, McpPolicy, ReconnectPlan, catalog_plan};

    #[test]
    fn filters_in_order_with_deny_precedence() {
        assert_eq!(catalog_plan(&[1, 1, 2, 3, 3, 2, 4, 2]), Ok(vec![1, 3]));
        assert_eq!(catalog_plan(&[u32::MAX, 1, 2, 3, 2, 1]), Ok(vec![0, 2]));
        assert_eq!(catalog_plan(&[0, 0, 1, 2]), Ok(vec![]));
        assert_eq!(catalog_plan(&[1, 1, 2]), Err(InvalidCatalogPlan));
    }

    #[test]
    fn safe_generation_and_stable_reconnect() {
        let mut mcp = McpPolicy::new(true, 2.0, 8.0, 2.0);
        let first = mcp.set_generation(true);
        assert!(mcp.accepts_generation(first));
        assert_eq!(mcp.plan_reconnect(false, 0.0), ReconnectPlan::Schedule(2.0));
        let second = mcp.set_generation(true);
        assert!(!mcp.accepts_generation(first));
        assert!(mcp.accepts_generation(second));
        assert_eq!(mcp.plan_reconnect(true, 0.0), ReconnectPlan::Ignore);
        assert_eq!(mcp.plan_reconnect(false, 0.0), ReconnectPlan::Schedule(4.0));
        mcp.mark_connected(10.0);
        assert!(mcp.reconnect_needs_time(false));
        assert_eq!(mcp.plan_reconnect(false, 18.0), ReconnectPlan::Schedule(2.0));
        mcp.close();
        assert!(!mcp.accepts_generation(second));
        assert_eq!(mcp.plan_reconnect(false, 30.0), ReconnectPlan::Ignore);
    }
}
