use super::super::super::*;
use super::super::provider_copilot::catalog_types::CopilotEndpoint;
use super::super::provider_copilot::catalog_types::CopilotGenerationModel;

publish_exports! {
    emit_0 named [
        [CopilotEndpoint],
    ] from "./catalog.ts"
}

literals! {
    internal inline CopilotEndpointDecisionSource {
        Override => "override",
        Catalog => "catalog",
        Allowlist => "allowlist",
        Default => "default",
    }
}

record! {
    #[doc = "The endpoint chosen for one model id, and who chose it."]
    exported named data CopilotEndpointDecision {
        #[doc = "The model id the decision is keyed by, verbatim as the caller spelled it."]
        readonly model: String => "model";
        #[doc = "The endpoint the request goes to."]
        readonly endpoint: CopilotEndpoint => "endpoint";
        #[doc = "Wire protocol id of the sub-protocol that serves {@link endpoint}."]
        readonly protocol_id: String => "protocolId";
        #[doc = "Which step of the decision order produced this."]
        #[doc = ""]
        #[doc = "Reported to observation (Requirement 9.8) so that when a model runs against"]
        #[doc = "the wrong endpoint, the log says who decided rather than leaving an operator"]
        #[doc = "to reconstruct it."]
        readonly source: CopilotEndpointDecisionSource => "source";
    }
}

record! {
    #[doc = "Memoized, append-only endpoint selection for one adapter instance."]
    exported named host CopilotEndpointRouter {
        #[doc = "Decide the endpoint for a model id."]
        #[doc = ""]
        #[doc = "MEMOIZED AND APPEND-ONLY: a key that already has a decision is returned"]
        #[doc = "unchanged and never recomputed. This is the mechanism that makes"]
        #[doc = "Requirement 9.7 hold — no code path can change its mind between two retries."]
        #[doc = "@param modelId - the wire model id of the request being dispatched."]
        #[doc = "@returns the decision for that model, recording it on first sight."]
        method decide: JsFn<(Arg<symbols::ModelId, String>,), CopilotEndpointDecision> => "decide";
        #[doc = "Feed in discovered catalog metadata."]
        #[doc = ""]
        #[doc = "Adds ONLY keys that have no decision yet; an id already decided is skipped"]
        #[doc = "even when the metadata now disagrees with the recorded decision."]
        #[doc = "@param models - the generation half of a {@link CopilotGenerationModel} list."]
        method learn: JsFn<(Arg<symbols::Models, ReadonlyArray<CopilotGenerationModel>>,), Void> => "learn";
        #[doc = "Every decision recorded so far, in the order it was recorded."]
        #[doc = "@returns a frozen snapshot, for `--models` and for the conformance harness."]
        method snapshot: JsFn<(), ReadonlyArray<CopilotEndpointDecision>> => "snapshot";
    }
}

record! {
    #[doc = "Construction options for {@link createCopilotEndpointRouter}."]
    exported named data CopilotEndpointRouterOptions {
        #[doc = "Endpoints pinned by the application, keyed by model id. Wins over every"]
        #[doc = "other source, including a catalog disclosure that contradicts it."]
        readonly overrides: Readonly<Record<String, CopilotEndpoint>> => "overrides", "Option::is_none";
        #[doc = "The full responses-prefix allowlist to use."]
        #[doc = ""]
        #[doc = "The caller passes the already-merged list — `copilotAdapter` spreads"]
        #[doc = "{@link COPILOT_RESPONSES_MODEL_PREFIXES} first and the user's additions"]
        #[doc = "after — so the \"adds, never replaces\" rule is visible at the call site"]
        #[doc = "instead of hidden in here. Defaults to the shipped list when omitted."]
        readonly prefixes: ReadonlyArray<String> => "prefixes", "Option::is_none";
    }
}

publish! {
    emit_1
    imports []
    items [
        CopilotEndpointDecision,
        CopilotEndpointRouter,
        CopilotEndpointRouterOptions,
    ]
}

pub mod symbols {
    symbols! {
        ModelId => "modelId",
        Models => "models",
    }
}
