use ai_agent_sdk_core::observation_keys;
use napi_derive::napi;

#[napi]
pub fn observation_key_flags(key: String) -> u32 {
    observation_keys::observation_key_flags(&key)
}
