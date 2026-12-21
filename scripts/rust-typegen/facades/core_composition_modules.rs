use crate::facades::*;

#[path = "../../../rust/core/src/composition/facade_constants.rs"]
mod core_composition_constants;
#[path = "../../../rust/core/src/runtime/decision_codes.rs"]
mod core_composition_decision_codes;
#[path = "../../../rust/core/src/routing/constants.rs"]
mod core_composition_failover;
#[path = "core_composition_shapes.rs"]
mod core_composition_shapes;
use Binding::{Type as Ty, Value as Val};
use core_composition_shapes::{Call, alias, declare_alias, declare_interface};

#[path = "core_composition_agent.rs"]
pub(super) mod agent;
#[path = "core_composition_delivery.rs"]
pub(super) mod delivery;
#[path = "core_composition_embedding.rs"]
pub(super) mod embedding;
#[path = "core_composition_entries.rs"]
pub(super) mod entries;
#[path = "core_composition_runtime_models.rs"]
pub(super) mod runtime_models;
#[path = "core_composition_runtime_owner.rs"]
pub(super) mod runtime_owner;
#[path = "core_composition_runtime_registry.rs"]
pub(super) mod runtime_registry;
