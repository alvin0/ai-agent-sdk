//! Capture dynamic HTTP provider configuration in the order used at construction.

/// An explicit empty list disables authentication. A single scheme is a one-entry list.
pub(crate) fn schemes<T, E>(value: T, sequence: impl FnOnce(&T) -> Result<Option<Vec<T>>, E>) -> Result<Vec<T>, E> {
    Ok(sequence(&value)?.unwrap_or_else(|| vec![value]))
}

/// Use the first matching declaration, including for per-call context policies.
/// A binding performs the equality check without coercing a caller's identifier.
#[cfg(any(
    feature = "js-glue",
    feature = "wire-responses",
    feature = "wire-openai-chat-completions",
    feature = "wire-anthropic-messages",
    feature = "wire-gemini-interactions"
))]
pub(crate) fn configured_model<T, E>(
    declarations: impl IntoIterator<Item = T>,
    matches: impl Fn(&T) -> Result<bool, E>,
) -> Result<Option<T>, E> {
    for row in declarations {
        if matches(&row)? {
            return Ok(Some(row));
        }
    }
    Ok(None)
}
