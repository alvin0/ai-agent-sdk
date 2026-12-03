use crate::{binding_error, typed_array::prepare_typed_array};
use ai_agent_sdk_core::sandbox;
use napi::{
    Env,
    bindgen_prelude::{Function, Result, Uint16ArraySlice, Uint32Array, Uint32ArraySlice},
};
use napi_derive::napi;

#[napi]
pub fn sandbox_grant_plan(
    env: Env,
    words: Uint32ArraySlice<'_>,
    compare_units: Uint16ArraySlice<'_>,
    baseline: f64,
) -> Result<Uint32Array> {
    let words = prepare_typed_array(&env, &words)?;
    let compare_units = prepare_typed_array(&env, &compare_units)?;
    sandbox::grant_plan(&words, &compare_units, baseline)
        .map(Uint32Array::from)
        .map_err(binding_error)
}

#[napi]
pub fn sandbox_narrow_authority(ceiling: f64, requested: f64) -> bool {
    sandbox::narrow_authority(ceiling, requested)
}

#[napi(ts_args_type = "readExceeded: (fact: number) => boolean")]
pub fn sandbox_resource_breach(read_exceeded: Function<'_, u32, bool>) -> Result<u32> {
    sandbox::resource_breach(|fact| read_exceeded.apply((), fact))
}
