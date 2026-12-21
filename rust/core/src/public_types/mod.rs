//! SDK contracts shared with the generated npm declarations.

#[macro_use]
mod macros;
#[macro_use]
mod catalog;
#[macro_use]
mod schema;
mod support;
pub use support::*;

/// Declaration contracts for the companion npm packages.
pub mod companions;

mod composition;
mod content;
mod hooks;
mod managed_team;
mod session;
mod team;
pub use self::{composition::*, content::*, hooks::*, managed_team::*, session::*, team::*};

pub mod contracts;
