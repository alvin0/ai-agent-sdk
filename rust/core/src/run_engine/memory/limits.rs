//! Builder validation uses the same capacity and seed checks as a bound memory.
use super::{AgentMemoryConfig, text_units};
use crate::{
    memory::{
        config::{
            check_injected, read_limits,
            seeds::{Budget, Rejection},
        },
        records::validation::{valid_content, valid_id},
    },
    provider_http::policy::js_trim,
    run_engine::{agent::Error, option_number},
};

impl AgentMemoryConfig {
    /// Resolve and validate a complete memory configuration before opening a
    /// session. Defaults enable objective capture with an empty seed list.
    pub fn validate(&self) -> Result<(), Error> {
        check_injected(option_number(self.max_injected_chars), "maxInjectedChars").map_err(Error::config)?;
        let limits = read_limits(
            |name, default| {
                Ok(match name {
                    "maxItems" => option_number(self.max_items),
                    "maxItemChars" => option_number(self.max_item_chars),
                    "maxStoredChars" => option_number(self.max_stored_chars),
                    _ => default,
                })
            },
            Error::config,
        )?;
        let mut budget = Budget::new(limits);
        for seed in &self.seed {
            if seed.id.as_deref().is_some_and(|id| !valid_id(id)) {
                return Err(Error::config(crate::memory::records::validation::ID));
            }
            if !valid_content(&seed.content) {
                return Err(Error::config(crate::memory::records::validation::CONTENT));
            }
            let id = budget.reserve(seed.id.as_deref()).map_err(fault)?;
            let chars = text_units(js_trim(&seed.content)).map_err(|_| Error::config("memory note is too long"))?;
            budget.add(&id, f64::from(chars)).map_err(fault)?;
        }
        budget.finish().map_err(fault)
    }
}

fn fault(rejection: Rejection) -> Error {
    Error::config(rejection.message())
}
