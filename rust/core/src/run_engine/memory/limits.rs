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
    pub(in crate::run_engine) fn validate_limits(&self) -> Result<[f64; 3], Error> {
        check_injected(option_number(self.max_injected_chars), "maxInjectedChars").map_err(Error::config)?;
        read_limits(
            |name, default| {
                Ok(match name {
                    "maxItems" => option_number(self.max_items),
                    "maxItemChars" => option_number(self.max_item_chars),
                    "maxStoredChars" => option_number(self.max_stored_chars),
                    _ => default,
                })
            },
            Error::config,
        )
    }

    /// Validate a definition's memory limits and seeds. Unlike live upserts,
    /// repeated seed identifiers in a definition are an error.
    pub fn validate(&self) -> Result<(), Error> {
        let mut budget = Budget::new(self.validate_limits()?);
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
