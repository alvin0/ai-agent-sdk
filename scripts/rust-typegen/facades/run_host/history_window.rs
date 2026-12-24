//! Project immutable Rust vocabulary only. No generated executable rules.
use super::Module;
#[path = "../../../../rust/core/src/history/selectors.rs"]
mod selectors;

// Probe inherited properties before registry admission, including when
// there is no user defaults object to capture.
const REGISTRY_DEFAULT_PROBES: [&str; 3] = ["maxTokens", "contextWindow", "inputModalities"];

pub(super) fn emit(m: &mut Module) {
    m.line(&format!(
        "export const registryDefaultProbes = {REGISTRY_DEFAULT_PROBES:?} as const"
    ));
    m.line(&format!(
        "export const assistantKind = {:?} as const",
        selectors::ASSISTANT
    ));
    m.line(&format!(
        "export const messageKinds = {:?} as const",
        selectors::MESSAGE_KINDS
    ));
    m.line(&format!(
        "export const appendSurface = {:?} as const",
        selectors::APPEND
    ));
    m.line(&format!(
        "export const textCapture = {} as const",
        selectors::TEXT_CAPTURE
    ));
}
