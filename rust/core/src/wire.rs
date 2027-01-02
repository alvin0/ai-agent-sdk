//! Provider wire decisions shared with the corresponding optional SDK package.
//! Each protocol feature can be compiled independently.

#[cfg(feature = "wire-anthropic-messages")]
pub mod anthropic;
#[cfg(feature = "wire-openai-chat-completions")]
pub mod chat;
#[cfg(feature = "wire-gemini-interactions")]
pub mod gemini;
pub mod protocol_constants;
#[cfg(feature = "wire-responses")]
pub mod responses;

#[cfg(any(
    feature = "decision",
    feature = "wire-anthropic-messages",
    feature = "wire-gemini-interactions",
    feature = "wire-openai-chat-completions",
    feature = "wire-responses"
))]
pub(crate) mod codec;

#[cfg(all(
    feature = "wire-responses",
    feature = "wire-openai-chat-completions",
    feature = "wire-anthropic-messages",
    feature = "wire-gemini-interactions"
))]
pub mod offline;
