use super::{EffectProfile, ModelFacts};
use crate::model_limits::fits_default_model;
use serde::Serialize;

/// The port activation receipt for a model run.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Binding<'a> {
    programs: bool,
    own_context: bool,
    bind_logger: bool,
    measure: bool,
    observe: bool,
    batch: u8,
    ahead: Option<&'static str>,
    progress: Option<u8>,
    model: Option<&'a ModelFacts>,
}

impl EffectProfile {
    /// Pick the read window once. Keep completed blocks live through the following read.
    pub fn binding(&self) -> Binding<'_> {
        let ahead = match (self.batch, self.progress) {
            (0 | 1, _) => None,
            (_, Some(_)) => Some("block-end usage finish"),
            _ => Some(concat!(
                "block-start text-delta reasoning-delta image-delta tool-call-delta ",
                "block-end usage usage-progress finish"
            )),
        };
        Binding {
            programs: self.programs,
            own_context: self.own_context,
            bind_logger: self.bind_logger,
            measure: self.measure,
            observe: self.observe,
            batch: self.batch,
            progress: self.progress,
            model: self.model.as_ref(),
            ahead,
        }
    }
}

/// Whether the default model adapter must check a request before starting.
pub fn check_model(
    tokens: Option<Option<f64>>,
    window: Option<f64>,
    image: Option<&str>,
    document: Option<&str>,
) -> bool {
    let unknown = |policy: &str| !matches!(policy, "strict" | "project");
    tokens.is_some_and(|value| !fits_default_model(value, window))
        || image.is_some_and(unknown)
        || document.is_some_and(unknown)
}

/// An unconditional policy does not inspect the failure code list.
pub fn registration_retry<E>(mode: Option<&str>, listed: impl FnOnce() -> Result<bool, E>) -> Result<bool, E> {
    Ok(mode == Some("always") || listed()?)
}

/// Decide which live fact the adapter lookup may read next.
pub fn adapter_probe(bits: u32) -> u32 {
    use super::codes::{AdapterFacts, AdapterGrant};
    let facts = AdapterFacts::from_bits(bits);
    if !facts.enabled || facts.middleware || facts.plugin {
        return AdapterGrant::SKIP;
    }
    if !facts.registered {
        return AdapterGrant::LOOKUP;
    }
    if !facts.inspected {
        return AdapterGrant::INSPECT;
    }
    if facts.eligible {
        AdapterGrant::USE_ADAPTER
    } else {
        AdapterGrant::SKIP
    }
}
