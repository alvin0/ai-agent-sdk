//! Resolve an idle removal and a read lease before invoking any application hooks.
pub(crate) enum Remove {
    Running,
    Detach,
    Forget,
    Unregister,
}

pub(crate) fn remove(running: bool) -> &'static [Remove] {
    if running {
        &[Remove::Running]
    } else {
        &[Remove::Detach, Remove::Forget, Remove::Unregister]
    }
}

pub(crate) enum WorkerRead<T> {
    Snapshot(Option<T>),
    Await,
}

impl<T> WorkerRead<T> {
    pub(crate) fn plan<E>(
        snapshot: bool,
        check: impl FnOnce() -> Result<(), E>,
        result: impl FnOnce() -> Result<Option<T>, E>,
    ) -> Result<Self, E> {
        if !snapshot {
            return Ok(Self::Await);
        }
        check()?;
        result().map(Self::Snapshot)
    }
}
