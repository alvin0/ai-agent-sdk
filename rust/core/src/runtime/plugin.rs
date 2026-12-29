//! Registry installation and dispatch admission. Handles, callbacks, and
//! exact string identity are retained by the embedding runtime.

use serde::Deserialize;

/// Effects required to publish a provider atomically and later release it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    /// Open a staging registrar.
    Stage,
    /// Run the provider's synchronous setup.
    Setup,
    /// Validate the live registrations again after setup.
    Prepare,
    /// Run cleanup for an installation that failed final validation.
    Rollback,
    /// Publish registrations and middleware together.
    Commit,
    /// Remove all registrations still owned by this installation.
    Remove,
    /// Publish the new registry generation.
    Notify,
    /// Run the provider's cleanup after removal.
    Cleanup,
}

/// A failed setup has no cleanup. A failed commit check does.
pub fn install<E>(mut perform: impl FnMut(Action) -> Result<(), E>) -> Result<(), E> {
    perform(Action::Stage)?;
    perform(Action::Setup)?;
    if let Err(failure) = perform(Action::Prepare) {
        perform(Action::Rollback)?;
        return Err(failure);
    }
    perform(Action::Commit)?;
    perform(Action::Notify)
}

/// Remove the generation before notifying subscribers or releasing resources.
pub fn uninstall<E>(mut perform: impl FnMut(Action) -> Result<(), E>) -> Result<(), E> {
    perform(Action::Remove)?;
    perform(Action::Notify)?;
    perform(Action::Cleanup)
}

/// String properties evaluated with the host's whitespace semantics.
#[derive(Clone, Copy, Debug, Deserialize)]
pub struct Name {
    /// The trimmed name contains a character.
    pub nonempty: bool,
    /// No leading or trailing whitespace.
    pub trimmed: bool,
}

/// Facts at each observable validation point of registration.
#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Admission {
    /// Check the id before reading the rest of a plugin.
    Identity { name: Name, installed: bool },
    /// A display label can have surrounding whitespace.
    Display { nonempty: bool },
    /// Check setup before resolving the family.
    Setup { callable: bool },
    /// Check the captured owner.
    Family { name: Name },
    /// Staging handles cannot outlive setup.
    Registrar { open: bool },
    /// Initial registration must have at least one route.
    Register { empty: bool },
    /// A disposed staged registration cannot be replaced.
    Replace { open: bool, active: bool },
    /// Reject a conflict before advancing the supplied iterator.
    Route { occupied: bool },
    /// Validate middleware before staging it.
    Middleware { callable: bool },
    /// Only a synchronous setup may produce a cleanup handle.
    Result {
        thenable: bool,
        absent: bool,
        callable: bool,
    },
}

/// The host renders names using the original caller values.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rejection {
    /// Invalid plugin identifier.
    InvalidId,
    /// Invalid provider definition or stage.
    Plugin(&'static str),
    /// Invalid route registration.
    Model { code: &'static str, message: &'static str },
    /// An active registration already owns the route.
    Conflict,
    /// The provided middleware was not callable.
    InvalidMiddleware,
}

impl Admission {
    /// Check one barrier without evaluating later user-supplied facts.
    pub fn check(self) -> Result<(), Rejection> {
        use Rejection::Plugin;
        match self {
            Self::Identity { name, .. } if !name.nonempty || !name.trimmed => Err(Rejection::InvalidId),
            Self::Identity { installed: true, .. } => Err(Plugin("is already installed")),
            Self::Display { nonempty: false } => Err(Plugin("displayName must be non-empty")),
            Self::Setup { callable: false } => Err(Plugin("setup must be a function")),
            Self::Family { name } if !name.nonempty || !name.trimmed => {
                Err(Plugin("family must be a non-empty trimmed string"))
            }
            Self::Registrar { open: false } => Err(Plugin("staging registrar is closed")),
            Self::Register { empty: true } => Err(Rejection::Model {
                code: "INVALID_ADAPTER",
                message: "an adapter must register at least one provider route",
            }),
            Self::Replace { open, active } if !open || !active => Err(Rejection::Model {
                code: "REGISTRATION_DISPOSED",
                message: "a disposed staged registration cannot replace routes",
            }),
            Self::Route { occupied: true } => Err(Rejection::Conflict),
            Self::Middleware { callable: false } => Err(Rejection::InvalidMiddleware),
            Self::Result { thenable: true, .. } => Err(Plugin("setup must be synchronous")),
            Self::Result {
                absent: false,
                callable: false,
                ..
            } => Err(Plugin("setup must be synchronous and return void or cleanup")),
            _ => Ok(()),
        }
    }
}

/// Decision for a registration-bound call.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dispatch {
    /// Consume the grant.
    Ready,
    /// This grant has already been consumed.
    Repeated,
    /// A different configuration was supplied.
    Changed,
}

/// Reject a second dispatch before asking for an equality comparison.
pub fn dispatch<E>(used: bool, equal: impl FnOnce() -> Result<bool, E>) -> Result<Dispatch, E> {
    if used {
        return Ok(Dispatch::Repeated);
    }
    Ok(if equal()? { Dispatch::Ready } else { Dispatch::Changed })
}

/// A token limit supplied by the adapter can be recomputed after failover.
pub fn adapter_default(explicit: bool, resolved: bool) -> bool {
    !explicit && resolved
}

#[cfg(test)]
mod tests {
    use super::{Action, Admission, Dispatch, Rejection, dispatch, install};

    #[test]
    fn used_calls_short_circuit_config_comparison() {
        assert_eq!(dispatch(true, || Err(())), Ok(Dispatch::Repeated));
        assert_eq!(dispatch(false, || Ok::<_, ()>(false)), Ok(Dispatch::Changed));
    }

    #[test]
    fn failed_prepare_rolls_back_without_publication() {
        let mut effects = Vec::new();
        let result = install(|action| {
            effects.push(action);
            if action == Action::Prepare {
                Err("invalid")
            } else {
                Ok(())
            }
        });
        assert_eq!(result, Err("invalid"));
        assert_eq!(
            effects,
            [Action::Stage, Action::Setup, Action::Prepare, Action::Rollback]
        );
        assert_eq!(Admission::Route { occupied: true }.check(), Err(Rejection::Conflict));
    }
}
