//! Provider wire decisions shared with the corresponding optional SDK package.
//! Each protocol feature can be compiled independently.

#[cfg(feature = "wire-anthropic-messages")]
pub mod anthropic;
#[cfg(feature = "wire-openai-chat-completions")]
pub mod chat;
#[cfg(feature = "wire-gemini-interactions")]
pub mod gemini;
#[cfg(feature = "wire-responses")]
pub mod responses;

/// Select nonempty content flushes before a control record or at message end.
/// The host owns all payloads and supplies content (1) and boundary (2) tags.
#[cfg(any(feature = "wire-gemini-interactions", feature = "wire-responses"))]
#[must_use]
pub fn request_group_plan(kinds: &[u8]) -> Vec<u8> {
    let mut has_content = false;
    let mut plan = Vec::with_capacity(kinds.len().saturating_add(1));
    for &kind in kinds {
        let flush = match kind {
            1 => {
                has_content = true;
                false
            }
            2 => core::mem::take(&mut has_content),
            _ => false,
        };
        plan.push(u8::from(flush));
    }
    plan.push(u8::from(has_content));
    plan
}
