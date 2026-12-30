//! Select model defaults for the session's normal route and invocation overrides.
use super::{WireFault, host_plan::codes::CallGrant, wire::decode};
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Override {
    route: Option<Route>,
    #[serde(default)]
    max_tokens: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Route {
    provider: Option<String>,
    model: Option<String>,
}

enum TokenSource {
    Omitted,
    Default,
    Invocation,
}

impl TokenSource {
    fn select(same_model: bool, requested: bool) -> Self {
        match (requested, same_model) {
            (true, _) => Self::Invocation,
            (false, true) => Self::Default,
            (false, false) => Self::Omitted,
        }
    }
}

/// Apply the same route grant used by the binding, without encoding a request.
pub(super) fn generation(
    definition: &super::agent::Definition,
    requested: Option<u32>,
    same_model: bool,
) -> (Option<u32>, Option<String>) {
    let tokens = match TokenSource::select(same_model, requested.is_some()) {
        TokenSource::Invocation => requested,
        TokenSource::Default => definition.max_tokens,
        TokenSource::Omitted => None,
    };
    let effort = definition.effort.as_ref().filter(|_| same_model).cloned();
    (tokens, effort)
}

pub(super) fn same_model(base: (&str, &str), selected: (Option<&str>, Option<&str>)) -> bool {
    selected.0 == Some(base.0) && selected.1 == Some(base.1)
}

/// Project route-dependent defaults for one session call.
pub fn call_config_projection(provider: &str, model: &str, encoded: &str) -> Result<u8, WireFault> {
    let requested: Override = decode(encoded)?;
    let same_model = requested
        .route
        .as_ref()
        .is_none_or(|target| same_model((provider, model), (target.provider.as_deref(), target.model.as_deref())));
    let token_source = match TokenSource::select(same_model, requested.max_tokens) {
        TokenSource::Omitted => 0,
        TokenSource::Default => CallGrant::DEFAULT_TOKENS,
        TokenSource::Invocation => CallGrant::INVOCATION_TOKENS,
    };
    let route = if same_model { CallGrant::SAME_MODEL } else { 0 };
    Ok(u8::try_from(route | token_source).unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::{WireFault, call_config_projection};

    #[test]
    fn only_a_route_change_discards_the_definition_defaults() -> Result<(), WireFault> {
        for (request, flags) in [
            ("{}", 5),
            (r#"{"maxTokens":true}"#, 6),
            (r#"{"route":{"provider":"fixture","model":"same"}}"#, 5),
            (r#"{"route":{"provider":"fixture","model":"another"}}"#, 0),
            (r#"{"route":{"provider":"other","model":"same"},"maxTokens":true}"#, 2),
        ] {
            assert_eq!(call_config_projection("fixture", "same", request)?, flags);
        }
        Ok(())
    }
}
