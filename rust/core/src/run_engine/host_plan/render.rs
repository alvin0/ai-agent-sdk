/// Issued after the tool returns and before any author callbacks.
#[derive(Debug, PartialEq, Eq)]
pub enum Render {
    /// The deadline takes precedence over the value and its metadata.
    Cancelled,
    /// Only the metadata for a failed capture can still be recorded.
    Metadata(u32),
    /// The tool may supply content and metadata for this value.
    Content,
}

impl Render {
    /// A body that cooperated with its own timeout may have returned a value.
    /// Preserve the renderer and metadata effects even when the timer owns the final result.
    pub fn returned<E>(
        expired: bool,
        observed: impl FnOnce() -> Result<bool, E>,
        inspect: impl FnOnce() -> Result<u32, E>,
    ) -> Result<Self, E> {
        Self::decide(expired && !observed()?, inspect)
    }

    /// A cancelled call never touches the returned graph.
    pub fn decide<E>(expired: bool, inspect: impl FnOnce() -> Result<u32, E>) -> Result<Self, E> {
        if expired {
            return Ok(Self::Cancelled);
        }
        Ok(match inspect()? {
            0 => Self::Content,
            facts => Self::Metadata(facts),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::Render;

    #[test]
    fn only_inspect_graphs_still_owned_by_the_tool() {
        assert_eq!(Render::decide(true, || Err(())), Ok(Render::Cancelled));
        assert_eq!(Render::decide(false, || Ok::<_, ()>(5)), Ok(Render::Metadata(5)));
        assert_eq!(Render::decide(false, || Ok::<_, ()>(0)), Ok(Render::Content));
    }
}
