use super::{SseError, SseLimits};

/// Whether a response has SSE framing, ignoring media parameters and ASCII case.
pub fn is_event_stream(content_type: &str) -> bool {
    content_type
        .split(';')
        .next()
        .is_some_and(|s| s.trim().eq_ignore_ascii_case("text/event-stream"))
}

pub(super) fn validate(headers: &[(String, String)], has_body: bool, limits: &SseLimits) -> Result<(), SseError> {
    let name = &limits.display_name;
    if !header(headers, "content-type").as_deref().is_some_and(is_event_stream) {
        return Err(SseError::new(
            "HTTP_STREAM_MEDIA_TYPE_INVALID",
            format!("{name} response is not text/event-stream"),
        ));
    }
    if !has_body {
        return Err(SseError::new(
            "STREAM_CLOSED",
            format!("{name} returned no response body"),
        ));
    }
    if header(headers, "content-length").is_some_and(|length| length_exceeds(&length, limits.max_response_bytes)) {
        return Err(limit_error(name, limits.max_response_bytes, "byte"));
    }
    Ok(())
}

fn header(headers: &[(String, String)], name: &str) -> Option<String> {
    let mut values = headers
        .iter()
        .filter(|(key, _)| key.eq_ignore_ascii_case(name))
        .map(|(_, value)| value.trim());
    let mut joined = values.next()?.to_owned();
    for value in values {
        joined.push_str(", ");
        joined.push_str(value);
    }
    Some(joined)
}

fn length_exceeds(value: &str, limit: usize) -> bool {
    !value.is_empty()
        && value.bytes().all(|byte| byte.is_ascii_digit())
        && value.parse::<usize>().map_or(true, |length| length > limit)
}

pub(super) fn origin(url: &str) -> &str {
    let Some((scheme, rest)) = url.split_once("://") else {
        return "null";
    };
    if !scheme.eq_ignore_ascii_case("https") && !scheme.eq_ignore_ascii_case("http") {
        return "null";
    }
    let authority = rest.split(['/', '?', '#', '\\']).next().unwrap_or_default();
    if authority.is_empty() || authority.contains('@') {
        return "null";
    }
    url.get(..scheme.len() + 3 + authority.len()).unwrap_or("null")
}

pub(super) fn validate_status(status: u16, name: &str, origin: &str) -> Result<(), SseError> {
    if (200..300).contains(&status) {
        return Ok(());
    }
    let error = match status {
        300..=399 => SseError::new(
            "HTTP_REDIRECT_REJECTED",
            "provider transport rejected a redirect before following it",
        ),
        _ => {
            let code = match status {
                401 | 403 => "AUTH".into(),
                400 | 404 | 413 | 422 => "INVALID_REQUEST".into(),
                429 => "RATE_LIMIT".into(),
                500.. => "SERVER".into(),
                _ => format!("HTTP_{status}"),
            };
            SseError::new(code, format!("{name} error (HTTP {status}) from {origin}"))
        }
    };
    Err(SseError {
        status: Some(status),
        ..error
    })
}

pub(super) fn limit_error(name: &str, limit: usize, unit: &str) -> SseError {
    SseError::new("TRANSPORT", format!("{name} response exceeds the {limit}-{unit} limit"))
}
