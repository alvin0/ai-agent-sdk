//! Admission between host effects. Capabilities are observations of JS
//! identity and presence. Only the plan decides what the host may do next.
#[path = "host_lifetimes.rs"]
pub mod lifetimes;
#[path = "host_steps.rs"]
pub mod steps;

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

fn pack<const N: usize>(flags: [bool; N]) -> u32 {
    flags
        .into_iter()
        .rev()
        .fold(0, |value, flag| (value << 1) | u32::from(flag))
}

pub fn stream_entry(bits: u32) -> u32 {
    let f = StreamEntry::from(bits);
    pack([f.team || f.programs, f.runtime, f.lifecycle && f.runtime])
}

pub fn turn_entry(bits: u32) -> u32 {
    let f = TurnEntry::from(bits);
    pack([f.has_tools && (f.programs || !f.standard), f.inline])
}

pub struct EffectProfile {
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
        own_context: f.direct && !f.accounting,
        bind_logger: !f.observer && f.logger,
        batch: if f.exact { 1 } else { 32 },
        progress: f.events.then_some(4),
        measure: f.work,
        observe: f.observer,
    }
}

pub fn surface_entry(bits: u32) -> u32 {
    let f = SurfaceEntry::from(bits);
    pack([!f.basic, f.clarification, f.clarification && f.interactive])
}

/// Queue validation is a synchronous barrier before depth, spawn timeout
/// and factory reads. A zero result indicates rejection.
pub fn team_close_default(queue: f64) -> u32 {
    if queue.fract() == 0.0 && (0.0..=1024.0).contains(&queue) {
        30_000
    } else {
        0
    }
}

pub fn model_entry(bits: u32) -> u32 {
    let f = ModelEntry::from(bits);
    pack([
        f.direct && f.adapter,
        f.direct && !f.adapter && f.transport && !f.observer && !f.scope,
    ])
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

pub fn policy_lifetime([policy, hook]: [bool; 2]) -> &'static str {
    if policy || hook { "keep" } else { "close" }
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

pub fn delivery([terminal, pull, events, failure]: [bool; 4]) -> &'static str {
    if terminal || pull && (events || failure) {
        "publish"
    } else {
        "advance"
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
