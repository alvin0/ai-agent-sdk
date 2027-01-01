//! Skill definition and resource manifest policy.

mod candidate;
pub(crate) mod catalog;
mod options;
pub(crate) mod prepare;
pub(crate) mod tools;
pub use options::AgentSkillOptions;
pub use tools::{SkillTool, SkillTools};
pub mod catalog_operations;
mod definition;
pub mod definition_constants;
pub mod discovery;
pub(crate) mod flow;
mod manifest;
pub(crate) mod ownership;
pub mod provider;
pub mod provider_constants;
pub mod provider_snapshot;
mod render;
pub mod resources;
pub(crate) mod revision;
pub mod sdk;
pub mod tool_names;
pub(crate) mod tool_options;
mod validation;

use serde_json::Value;

pub use candidate::{
    SKILL_CANDIDATE_LIMITS, SkillCandidateLimits, SkillCandidateRejectionReason, SkillCandidateValidationError,
};
pub(crate) use definition::INLINE_KIND;
pub use definition::{DEFAULT_INVOCATION, DEFAULT_ORIGINS};
pub use manifest::compare_labels;

use crate::io::bridge::{PolicyEffect, PolicyResult, policy_fault};

pub fn dispatch(operation: &str, input: &Value, host: &mut PolicyEffect<'_>) -> PolicyResult {
    match operation {
        "identity" | "text" | "path" | "size" | "invocationField" => validation::dispatch(operation, input),
        "definition"
        | "providerDefinition"
        | "candidateDefinition"
        | "definitionResource"
        | "definitionResourceSummary" => definition::dispatch(operation, input, host),
        "revisionEqual" => revision::equal(host),
        "providerCatalogSnapshot" | "providerSkillReference" => provider_snapshot::dispatch(operation, input, host),
        "catalogInstall" => catalog_operations::install(input, host),
        "catalogOwner" => {
            if host("owner", Value::Null)? != true {
                host("invalid", Value::Null)?;
            }
            Ok(Value::Null)
        }
        "catalogCommit" => discovery::commit(input, host),
        "catalog" => catalog::render(input, host),
        "render" => render::render(input),
        "chunk" => render::chunk(input),
        "toolOptions" | "toolArguments" => tool_options::dispatch(operation, input, host),
        "manifest" => manifest::plan(host, input),
        _ => Err(policy_fault("TypeError", "Unknown skill policy operation")),
    }
}
