//! Portable coordination policies for local and managed teams.

mod arguments;
pub(crate) mod board;
pub mod board_driver;
pub(crate) mod board_tools;
pub mod compact_results;
mod composed;
pub use composed::{Attachment, Composition, DefinedMember, JoinedMember};
pub mod composed_runtime;
pub mod coordination;
pub mod deadline;
pub(crate) mod defaults;
pub mod factory;
pub mod features;
pub(crate) mod forum;
pub mod guidance_text;
pub(crate) mod memory;
pub(crate) mod teardown;
pub(crate) mod worker_launch;
pub use board::Board;
mod delegation;
pub(crate) use delegation::check_recipient;
pub(crate) mod drive;
pub mod join;
pub(crate) mod journal;
mod lifecycle;
mod managed_batch;
pub(crate) use managed_batch::{compact_worker_error, compact_worker_warnings};
pub(crate) mod managed_catalog;
mod managed_close;
pub(crate) mod managed_collaboration;
pub(crate) mod managed_prompt;
mod managed_scheduling;
mod managed_settlements;
pub(crate) mod settlement_queue;
pub(crate) use validation::{check_context, validate_member_name};
pub(crate) mod host_ports;
pub(crate) mod host_receipts;
mod managed_spawn;
mod managed_state;
pub mod member_support;
pub(crate) mod membership;
mod notices;
pub(crate) mod option_rules;
mod ordered;
mod policy;
mod progress;
mod prompt;
mod receipts;
pub(crate) mod result_page;
pub(crate) mod validation;
pub(crate) use validation::validate_team_id;
pub mod wake;
pub mod worker;

pub use notices::Notices;
pub use ordered::OrderedSlots;
pub use policy::dispatch;
pub use receipts::Receipts;

mod roster;
pub use roster::Roster;

pub mod linked;
mod remote;
pub use remote::{remote_task, send_remote};

mod batch_task;
mod input_task;
mod observation;
mod progress_state;
mod surface;
mod surface_model;
pub use surface::TeamSurface;
pub(crate) use surface_model::{
    Dependency, check_batch_payload, dependency_page_text, dependency_summary, owned_batch_payload,
};
pub use surface_model::{ToolDepth, filter_tools_by_depth};
pub(crate) use surface_model::{missing_worker_guards, worker_access_name};
