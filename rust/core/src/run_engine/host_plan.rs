//! Admission between host effects. Capabilities are observations of JS
//! identity and presence. Only the plan decides what the host may do next.
/// Operation boundaries in caller-owned ledgers.
pub mod accounting;
/// Open the model and tool effect ports.
pub mod binding;
pub(crate) mod codes;
#[path = "host_lifetimes.rs"]
pub mod lifetimes;
#[path = "host_steps.rs"]
pub mod steps;
/// Opening and closing a direct turn.
pub mod turn;

/// Pull grants for timed or interrupted model iterators.
pub mod cursor;
/// Ownership and accounting at the end of a read.
pub mod read;
/// Inspect a returned tool value before author callbacks.
pub mod render;

macro_rules! layout {
    ($name:ident { $($field:ident),+ $(,)? }) => {
        #[derive(Clone, Copy)]
        struct $name { $( $field: bool ),+ }
        impl From<u32> for $name {
            fn from(mut bits:u32) -> Self {
                let answer = Self {
                    $($field: { let set = bits & 1 != 0; bits >>= 1; set }),+
                };
                let _=bits;
                answer
            }
        }
    };
}
include!("host_facts.rs");
/// Delivery and slot grants.
pub mod wave;

/// What the engine learns about the host of the model calls. `limited` says
/// that the request sets a limit or an input policy.
#[derive(serde::Serialize)]
pub struct ModelFacts {
    pub accounting: bool,
    pub native: bool,
    pub report: bool,
    pub policy: bool,
    pub observer: bool,
    pub limited: bool,
}

pub struct EffectProfile {
    pub signal: bool,
    pub programs: bool,
    pub model: Option<ModelFacts>,
    pub own_context: bool,
    pub bind_logger: bool,
    pub batch: u8,
    pub progress: Option<u8>,
    pub measure: bool,
    pub observe: bool,
}

pub fn effect_entry(bits: u32) -> EffectProfile {
    let f = EffectEntry::from(bits);
    EffectProfile {
        signal: f.signal,
        programs: f.programs,
        model: f.direct.then_some(ModelFacts {
            accounting: f.accounting,
            native: f.native,
            report: f.report,
            policy: f.policy,
            observer: f.observer,
            limited: f.limited,
        }),
        own_context: f.direct && !f.accounting,
        bind_logger: !f.observer && f.logger,
        batch: if f.exact { 1 } else { 32 },
        progress: f.events.then_some(4),
        measure: f.work,
        observe: f.observer,
    }
}

/// Queue validation is a synchronous barrier before depth, spawn timeout
/// and factory reads. A zero result indicates rejection.
pub fn team_close_default(queue: f64) -> u32 {
    if queue.fract() == 0.0 && (0.0..=1024.0).contains(&queue) {
        super::resident::DEFAULT_WORKER_CLOSE_TIMEOUT_MS
    } else {
        0
    }
}

/// These are properties of the issued batch, independent of the identities
/// of the JS functions. In particular the commit receipt survives abort.
#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Plan {
    /// Return the issued receipt even after cancellation.
    Commit,
    /// Finish a lifecycle callback after cancellation.
    Cleanup,
    /// The abort came first, and the callback still hears about it.
    Late,
    /// Use a registered adapter when available.
    Adapter,
    /// Check for a direct transport.
    Transport,
    /// Try an adapter before the transport.
    AdapterOrTransport,
}

impl Plan {
    /// Available sources, in lookup order, for a request with or without a model name.
    pub(crate) fn sources(plan: Option<Self>, named: bool) -> [bool; 2] {
        [
            named && matches!(plan, Some(Self::Adapter | Self::AdapterOrTransport)),
            matches!(plan, Some(Self::Transport | Self::AdapterOrTransport)),
        ]
    }
}

/// Selection order for a model stream. A missing transport falls back to the registry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModelRoute {
    /// Direct adapter with its own observation context.
    Adapter,
    /// Look up a transport registration before using the registry.
    Transport,
    /// The registry handles the entire call.
    Registry,
}

impl ModelRoute {
    /// Inspect observation scope only for an otherwise eligible transport.
    pub fn select<E>(
        [direct, adapter, transport]: [bool; 3],
        observed: impl FnOnce() -> Result<bool, E>,
    ) -> Result<Self, E> {
        Ok(match (direct, adapter, transport) {
            (true, true, _) => Self::Adapter,
            (true, false, true) if !observed()? => Self::Transport,
            _ => Self::Registry,
        })
    }

    /// Resolve the optional registration without a second lookup.
    pub fn resolve(self, available: impl FnOnce() -> bool) -> Self {
        match self {
            Self::Transport if !available() => Self::Registry,
            route => route,
        }
    }
}

/// A source lookup or the final route of a model dispatch.
pub enum Source {
    /// Ask the host for a native model adapter.
    LookupAdapter,
    /// Check whether observation already owns the request.
    ReadContext,
    /// Inspect the transport registration.
    LookupTransport,
    /// Use the granted route.
    Launch(ModelRoute),
}

/// Capture only the facts required for the next lookup. Context can be
/// supplied lazily, since it can borrow an observation scope.
pub struct Sources {
    /// The request carries the name of a model.
    pub named: bool,
    /// The caller supports direct adapter calls.
    pub direct: bool,
    /// Whether a matching adapter was found.
    pub adapter: Option<bool>,
    /// Whether the invocation already owns an observation scope.
    pub observed: Option<bool>,
    /// A matching transport registration was located.
    pub transport: Option<bool>,
}

impl Sources {
    /// Request one optional lookup, or grant dispatch.
    pub fn next(self, plan: Option<Plan>) -> Source {
        let [lookup, fallback] = Plan::sources(plan, self.named);
        if lookup && self.adapter.is_none() {
            return Source::LookupAdapter;
        }
        let choices = [self.direct, self.adapter == Some(true), fallback];
        let Ok(route) = ModelRoute::select(choices, || self.observed.ok_or(())) else {
            return Source::ReadContext;
        };
        if route == ModelRoute::Transport && self.transport.is_none() {
            return Source::LookupTransport;
        }
        Source::Launch(route.resolve(|| self.transport == Some(true)))
    }
}

/// Preserve the existing numeric projection for low-level callers.
pub fn model_entry(bits: u32) -> u32 {
    let f = ModelEntry::from(bits);
    let selected = ModelRoute::select([f.direct, f.adapter, f.transport], || {
        Ok::<_, std::convert::Infallible>(f.observer || f.scope)
    });
    match selected {
        Ok(ModelRoute::Adapter) => 1,
        Ok(ModelRoute::Transport) => 2,
        Ok(ModelRoute::Registry) => 0,
    }
}

/// The system text can pass through unchanged when neither a team nor an
/// additional instruction contributes a section. Skills render before either.
pub fn instruction_base([skills]: [bool; 1]) -> &'static str {
    if skills { "render" } else { "base" }
}

pub fn instruction_sections([team, overlay]: [bool; 2]) -> &'static str {
    match (team, overlay) {
        (true, _) => "team",
        (false, true) => "overlay",
        (false, false) => "direct",
    }
}

/// A final model receipt always publishes accounting, even alongside a
/// failure. Maintenance and failure alone drain the provider sequence once.
pub fn receipt_scope([model, drain, closed, eof, maintenance, failed]: [bool; 6]) -> &'static str {
    if model || closed || eof {
        "model"
    } else if drain || maintenance || failed {
        "sequence"
    } else {
        "retain"
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn observation_precludes_direct_transport() {
        for bits in 0..32 {
            let f = ModelEntry::from(bits);
            let plan = model_entry(bits);
            assert_ne!(plan, 3);
            if f.scope || f.observer {
                assert_eq!(plan & 2, 0)
            }
            if !f.direct {
                assert_eq!(plan, 0)
            }
        }
    }
    #[test]
    fn queue_is_bounded_before_factory_dispatch() {
        for n in [f64::NAN, f64::INFINITY, -1.0, 1.2, 1025.0] {
            assert_eq!(team_close_default(n), 0);
        }
        for n in [0.0, 1024.0] {
            assert_eq!(team_close_default(n), 30000);
        }
    }
}

#[cfg(test)]
mod route_tests {
    use super::{ModelRoute, Plan};

    #[test]
    fn resolution_skips_lookups_that_cannot_change_the_route() -> Result<(), String> {
        let unused = || Err(String::from("unexpected observation read"));
        let both = Some(Plan::AdapterOrTransport);
        assert_eq!(Plan::sources(both, false), [false, true]);
        assert_eq!(Plan::sources(both, true), [true, true]);
        assert_eq!(Plan::sources(None, true), [false, false]);
        assert_eq!(ModelRoute::select([false, true, true], unused)?, ModelRoute::Registry);
        assert_eq!(ModelRoute::select([true, true, true], unused)?, ModelRoute::Adapter);
        let fallback = [true, false, true];
        assert_eq!(
            ModelRoute::select(fallback, || Ok::<_, String>(true))?,
            ModelRoute::Registry
        );
        let route = ModelRoute::select(fallback, || Ok::<_, String>(false))?;
        assert_eq!(route.resolve(|| false), ModelRoute::Registry);
        assert_eq!(route.resolve(|| true), ModelRoute::Transport);
        Ok(())
    }
}
