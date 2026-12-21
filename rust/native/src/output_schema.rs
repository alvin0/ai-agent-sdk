use ai_agent_sdk_core::tool_output::{schema, schema_tree};
use napi::bindgen_prelude::{Env, Float64ArraySlice, Result};
use napi_derive::napi;

use crate::typed_array::prepare_typed_array;

#[napi]
pub fn output_schema_supported_facts(env: Env, facts: Float64ArraySlice<'_>) -> Result<bool> {
    let facts = prepare_typed_array(&env, &facts)?;
    Ok(schema::supported(&facts))
}

#[napi]
pub fn validate_captured_output_schema(
    env: Env,
    schema: Float64ArraySlice<'_>,
    value: Float64ArraySlice<'_>,
) -> Result<u32> {
    let schema = prepare_typed_array(&env, &schema)?;
    let value = prepare_typed_array(&env, &value)?;
    Ok(schema_tree::validate(&schema, &value) as u32)
}

#[napi]
pub struct OutputSchemaValidator {
    inner: schema::OutputSchemaValidator,
}

#[napi]
impl OutputSchemaValidator {
    #[napi(constructor)]
    pub fn new() -> Self {
        Self {
            inner: schema::OutputSchemaValidator::default(),
        }
    }

    #[napi]
    pub fn visit_limit(&self) -> u32 {
        schema::OutputSchemaValidator::visit_limit()
    }

    #[napi]
    pub fn observe(&mut self, env: Env, facts: Float64ArraySlice<'_>, visits: u32) -> Result<()> {
        let facts = prepare_typed_array(&env, &facts)?;
        self.inner.observe(&facts, visits);
        Ok(())
    }

    #[napi]
    pub fn verdict(&self) -> u32 {
        self.inner.verdict() as u32
    }
}

impl Default for OutputSchemaValidator {
    fn default() -> Self {
        Self::new()
    }
}

#[napi]
pub fn tool_output_schema_supported(env: Env, schema: Float64ArraySlice<'_>) -> Result<bool> {
    let schema = prepare_typed_array(&env, &schema)?;
    Ok(schema_tree::supports(&schema))
}
