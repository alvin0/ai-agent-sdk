//! Registration facts for captured tool policy capabilities.
use crate::run_engine::authorization::PolicyId;
use serde::Deserialize;

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(in crate::run_engine) struct Callback {
    pub(in crate::run_engine) id: PolicyId,
    pub(in crate::run_engine) before: bool,
    pub(in crate::run_engine) permission: bool,
    pub(in crate::run_engine) denied: bool,
    #[serde(default)]
    pub(in crate::run_engine) after: bool,
    #[serde(default)]
    pub(in crate::run_engine) around: bool,
}
