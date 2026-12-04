use ai_agent_sdk_core::compaction_config;
use napi::bindgen_prelude::{FnArgs, Function, Result};
use napi_derive::napi;

type Reader<'a> = Function<'a, FnArgs<(u32, f64)>, f64>;

#[napi(ts_args_type = "read: (fact: number, fallback: number) => number")]
pub fn validate_compaction_config(read: Reader<'_>) -> Result<u32> {
    compaction_config::validate_compaction_config(|fact, fallback| read.apply((), (fact as u32, fallback).into()))
        .map(|error| error.map_or(0, |error| error as u32))
}
