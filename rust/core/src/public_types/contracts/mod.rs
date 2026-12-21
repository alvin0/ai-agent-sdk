//! Core contract modules shared by Cargo and the TypeScript declaration emitter.

pub mod agent;
pub mod agent_public;
pub mod composition;
pub mod contract;
pub mod embedding;
pub mod index;
pub mod internal;
pub mod logging;
pub mod message;
pub mod observability;
pub mod observation;
pub mod plugin;
pub mod primitives;
pub mod provider;
pub mod runtime;
pub mod stream;
pub mod support_safe;

pub(crate) mod outputs;
