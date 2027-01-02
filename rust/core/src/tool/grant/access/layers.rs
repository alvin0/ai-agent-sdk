//! A session can replace defaults or restrict an existing program grant.
use super::{ProgramExposure, Selection};

pub(crate) struct Bound<T> {
    pub(crate) agent: T,
    pub(crate) session: T,
}

impl<T: Clone> Bound<T> {
    pub(crate) fn read<E>(
        agent: Option<T>,
        default: impl FnOnce() -> Result<T, E>,
        session: impl FnOnce() -> Result<Option<T>, E>,
    ) -> Result<Self, E> {
        let agent = match agent {
            Some(value) => value,
            None => default()?,
        };
        Ok(Self::new(agent, session()?))
    }

    pub(crate) fn new(agent: T, session: Option<T>) -> Self {
        let session = session.unwrap_or_else(|| agent.clone());
        Self { agent, session }
    }
}

pub(crate) struct Layers<A, C, V> {
    pub(crate) children: Bound<A>,
    pub(crate) calls: Bound<C>,
    pub(crate) exposure: V,
}

impl<A: Clone, C, V> Layers<A, C, V> {
    pub(crate) fn resolve<E>(
        children: Bound<A>,
        calls: Bound<C>,
        exposure: Option<V>,
        inherited: impl FnOnce() -> Result<V, E>,
    ) -> Result<Self, E> {
        let exposure = match exposure {
            Some(value) => value,
            None => inherited()?,
        };
        Ok(Self {
            children,
            calls,
            exposure,
        })
    }

    // Only allowing ordinary calls can widen visibility. Preserve short-circuiting of live options.
    pub(crate) fn check<E>(
        &self,
        outside: bool,
        (visibility, count): (impl Fn(&V) -> ProgramExposure, impl Fn(&C) -> Option<f64>),
        inherited: impl FnOnce() -> Result<ProgramExposure, E>,
    ) -> Result<Result<(), &'static str>, E> {
        let requested = visibility(&self.exposure);
        let previous = if requested == ProgramExposure::Both {
            inherited()?
        } else {
            requested
        };
        Ok(requested.check(
            outside,
            (count(&self.calls.session), count(&self.calls.agent)),
            previous,
        ))
    }

    pub(crate) fn select(self, restricted: bool, role: Option<A>, base: ProgramExposure) -> (Selection<A>, C, V) {
        let plan = Selection::resolve(self.children.agent, (self.children.session, restricted), role, base);
        (plan, self.calls.session, self.exposure)
    }
}
