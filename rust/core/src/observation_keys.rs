mod redaction;

pub use redaction::{ObservationRedactionScanner, redact_inline_secrets};

pub(crate) const SECRET: u32 = 1;
pub(crate) const CONTENT: u32 = 2;
pub(crate) const SAFE_HEADER: u32 = 4;

const SECRET_FRAGMENTS: [&str; 7] = [
    "apikey",
    "accesstoken",
    "refreshtoken",
    "idtoken",
    "clientsecret",
    "password",
    "sessionsecret",
];

/// Match ECMAScript lowercasing for the ASCII letters and digits retained in observation keys.
pub fn normalize_observation_key(value: &str) -> String {
    value
        .to_lowercase()
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .collect()
}

/// Classify a host-normalized observation key (or a lowercased header name).
pub fn observation_key_flags(key: &str) -> u32 {
    let secret = matches!(key, "authorization" | "proxyauthorization" | "cookie" | "setcookie")
        || SECRET_FRAGMENTS.iter().any(|part| key.contains(part));
    let content = matches!(
        key,
        "answer"
            | "arguments"
            | "body"
            | "completion"
            | "content"
            | "document"
            | "filecontent"
            | "filedata"
            | "image"
            | "input"
            | "messages"
            | "output"
            | "prompt"
            | "reasoning"
            | "requestbody"
            | "responsebody"
            | "result"
            | "text"
            | "toolarguments"
            | "toolresult"
    );
    let safe_header = matches!(
        key,
        "accept" | "content-type" | "request-id" | "traceparent" | "user-agent"
    );
    (u32::from(secret) * SECRET) | (u32::from(content) * CONTENT) | (u32::from(safe_header) * SAFE_HEADER)
}

#[cfg(test)]
mod tests {
    use super::observation_key_flags;

    #[test]
    fn distinguishes_secret_fragments_content_and_header_names() {
        assert_eq!(observation_key_flags("proxyauthorization"), 1);
        assert_eq!(observation_key_flags("prefixapikeysuffix"), 1);
        assert_eq!(observation_key_flags("toolresult"), 2);
        assert_eq!(observation_key_flags("content-type"), 4);
        assert_eq!(observation_key_flags("contenttype"), 0);
        assert_eq!(observation_key_flags("requestbody2"), 0);
    }
}
