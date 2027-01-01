//! Fields supplied by discovery override conflicting values returned by a load.
use super::Kind;

pub(crate) struct Listing<T, I> {
    pub(crate) id: T,
    pub(crate) source: T,
    pub(crate) provider: T,
    pub(crate) invocation: I,
}

pub(crate) struct Overlay<T, I, B> {
    pub(crate) id: Option<T>,
    pub(crate) source: T,
    pub(crate) provider: T,
    pub(crate) invocation: I,
    pub(crate) base: Option<B>,
}

impl<T, I> Listing<T, I> {
    pub(crate) fn overlay<B>(self, kind: Kind, explicit: Option<B>, listed: Option<B>) -> Overlay<T, I, B> {
        let (id, base) = match kind {
            Kind::Plugin => (Some(self.id), explicit),
            Kind::Legacy | Kind::Direct => (None, explicit.or(listed)),
        };
        Overlay {
            id,
            source: self.source,
            provider: self.provider,
            invocation: self.invocation,
            base,
        }
    }
}

/// The loaded manifest, even an empty one, replaces the one saved on activation.
pub(crate) fn advertised<T, E>(
    current: Option<T>,
    active: impl FnOnce() -> Result<Option<T>, E>,
    contains: impl FnOnce(T) -> Result<bool, E>,
) -> Result<bool, E> {
    let manifest = match current {
        Some(list) => Some(list),
        None => active()?,
    };
    manifest.map_or(Ok(false), contains)
}
