//! Runtime defaults are opt-in. A local managed program always takes precedence.
use super::{Error, ProgramPolicy, access};

impl ProgramPolicy {
    /// Bind the default only for an opt-in definition without a managed program.
    /// Explicit, independently named grants are left alone.
    pub fn bind_default<T: Clone>(
        enabled: bool,
        programs: &mut Vec<T>,
        default: Option<&T>,
        policy: impl Fn(&T) -> &Self,
    ) -> Result<(), Error> {
        if !enabled {
            return Ok(());
        }
        let explicit = programs.iter().find(|program| policy(program).managed);
        let selected = access::provider(explicit.map(Some), default, |p| p.is_some_and(|p| policy(p).managed))
            .map_err(|(code, message)| Error::Tool {
                code: code.into(),
                message: message.into(),
            })?;
        if explicit.is_none()
            && let Some(provider) = selected
        {
            programs.push(provider.clone());
        }
        Ok(())
    }
}
