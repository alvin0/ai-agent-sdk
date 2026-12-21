//! Copilot conformance data: the SSE frames each of its two endpoints speaks, the pinned model id
//! and the token-exchange identities. The testkit facade is generated from these.

/// Text body every complete stream produces, on both protocols.
pub const COPILOT_CONFORMANCE_TEXT: &str = "ok";
/// Model id both passes use, so the only difference between them is the endpoint override.
pub const COPILOT_CONFORMANCE_MODEL: &str = "copilot-conformance";
/// Path fragment identifying the exchange request, on any GitHub API base.
pub const COPILOT_TOKEN_EXCHANGE_PATH: &str = "/copilot_internal/v2/token";
/// The long-lived GitHub token a conformance credential store holds.
pub const COPILOT_CONFORMANCE_GITHUB_TOKEN: &str = "ghu_conformance_github_token";
/// The short-lived API token the exchange hands back, kept distinct from the tier above.
pub const COPILOT_CONFORMANCE_API_TOKEN: &str = "conformance-copilot-api-token";

/// The `/responses` prelude, up to but excluding the terminal event.
pub const RESPONSES_PRELUDE: [&str; 4] = [
    r#"data: {"type":"response.created","response":{"id":"copilot-r1"}}"#,
    r#"data: {"type":"response.output_item.added","item":{"id":"i1","type":"message"}}"#,
    r#"data: {"type":"response.output_text.delta","item_id":"i1","delta":"ok"}"#,
    concat!(
        r#"data: {"type":"response.output_item.done","item":{"id":"i1","type":"message","#,
        r#""content":[{"type":"output_text","text":"ok"}]}}"#,
    ),
];

/// `/responses` terminal events: authoritative usage, no usage, contradictory usage.
pub const RESPONSES_TERMINALS: [Option<&str>; 3] = [
    Some(concat!(
        r#"data: {"type":"response.completed","response":{"id":"copilot-r1","#,
        r#""usage":{"input_tokens":3,"output_tokens":2,"total_tokens":5}}}"#,
    )),
    Some(r#"data: {"type":"response.completed","response":{"id":"copilot-r1"}}"#),
    Some(concat!(
        r#"data: {"type":"response.completed","response":{"id":"copilot-r1","#,
        r#""usage":{"input_tokens":3,"output_tokens":2,"total_tokens":1}}}"#,
    )),
];

/// The `/chat/completions` prelude, up to but excluding the usage-only chunk.
pub const CHAT_PRELUDE: [&str; 3] = [
    concat!(
        r#"data: {"id":"chatcmpl-copilot","object":"chat.completion.chunk","#,
        r#""choices":[{"index":0,"delta":{"role":"assistant","content":""},"finish_reason":null}]}"#,
    ),
    concat!(
        r#"data: {"id":"chatcmpl-copilot","object":"chat.completion.chunk","#,
        r#""choices":[{"index":0,"delta":{"content":"ok"},"finish_reason":null}]}"#,
    ),
    concat!(
        r#"data: {"id":"chatcmpl-copilot","object":"chat.completion.chunk","#,
        r#""choices":[{"index":0,"delta":{},"finish_reason":"stop"}]}"#,
    ),
];

/// `/chat/completions` usage chunks, which arrive after the terminal finish with no choices.
pub const CHAT_TERMINALS: [Option<&str>; 3] = [
    Some(concat!(
        r#"data: {"id":"chatcmpl-copilot","object":"chat.completion.chunk","choices":[],"#,
        r#""usage":{"prompt_tokens":3,"completion_tokens":2,"total_tokens":5}}"#,
    )),
    None,
    Some(concat!(
        r#"data: {"id":"chatcmpl-copilot","object":"chat.completion.chunk","choices":[],"#,
        r#""usage":{"prompt_tokens":3,"completion_tokens":2,"total_tokens":1}}"#,
    )),
];

/// Endpoint, its wire path and the exported frames constant, in the order a suite runs them.
pub const COPILOT_ENDPOINTS: [(&str, &str, &str); 2] = [
    ("responses", "/responses", "COPILOT_RESPONSES_FRAMES"),
    (
        "chat-completions",
        "/chat/completions",
        "COPILOT_CHAT_COMPLETIONS_FRAMES",
    ),
];
