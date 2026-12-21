use ai_agent_sdk_core::sandbox;
use napi::bindgen_prelude::{Function, Result};
use napi_derive::napi;

#[napi(ts_args_type = "operation: string, input: string, compare: (pairJson: string) => number")]
pub fn sandbox_call(operation: String, input: String, compare: Function<'_, String, i32>) -> Result<String> {
    let mut failure = None;
    let result = sandbox::call(&operation, &input, |pair| {
        if failure.is_none() {
            match compare.apply((), pair.into()) {
                Ok(result) => return result.cmp(&0),
                Err(error) => failure = Some(error),
            }
        }
        std::cmp::Ordering::Equal
    });
    failure.map_or(Ok(result), Err)
}

#[napi(ts_args_type = "any: boolean, read: (selector: number) => number")]
pub fn sandbox_resources(any: bool, read: Function<'_, u32, f64>) -> Result<u32> {
    sandbox::decide_resources(any, |selector| read.apply((), selector))
}

#[napi]
pub fn sandbox_mode_rank(mode: String) -> i32 {
    sandbox::mode_rank(&mode)
}

#[napi]
pub fn sandbox_policy_index(root: String, selectors: i32) -> u32 {
    sandbox::scalar_choice(&root, selectors)
}
