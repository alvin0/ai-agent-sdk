pub const ANTIGRAVITY_CLIENT_ID_ENV: &str = "AI_AGENT_SDK_ANTIGRAVITY_CLIENT_ID";
pub const ANTIGRAVITY_CLIENT_SECRET_ENV: &str = "AI_AGENT_SDK_ANTIGRAVITY_CLIENT_SECRET";

pub fn should_check_client_match(explicit_id: bool, environment_id: bool) -> bool {
    explicit_id && environment_id
}

pub fn use_environment_secret(check_match: bool, ids_match: bool) -> bool {
    !check_match || ids_match
}
