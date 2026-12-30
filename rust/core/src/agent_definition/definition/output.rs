//! Shared admission for definition and invocation schemas.
pub(super) const INVALID: &str = "agent outputFormat must be text or a bounded JSON Schema with a valid name";

pub(crate) fn output_name(name: &str) -> Result<(), &'static str> {
    if (1..=64).contains(&name.len())
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
    {
        Ok(())
    } else {
        Err(INVALID)
    }
}
