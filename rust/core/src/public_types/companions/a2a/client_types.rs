use super::super::super::team::LinkAgentOptions;
use super::super::super::*;

external! { data AgentCard => TypeAgentCard }
external! { host Client => TypeClient }
external! { host ClientFactory => TypeClientFactory }
external! { host RequestOptions => TypeRequestOptions }
external! { host SdkLogger => TypeSdkLogger }
external! { data StreamResponse => TypeStreamResponse }
external! { data SupportSafeError => TypeSupportSafeError }
external! { host URL => TypeUrl }

literals! {
    internal inline A2AAgentLinkOptionsServiceParametersKey {
        ServiceParameters => "serviceParameters",
    }
}

record! {
    exported named host A2AAgentLinkOptions {
        readonly logger: SdkLogger => "logger", "Option::is_none";
        readonly agent_id: String => "agentId", "Option::is_none";
        readonly base_url: String => "baseUrl", "Option::is_none";
        readonly card_path: String => "cardPath", "Option::is_none";
        readonly agent_card: AgentCard => "agentCard", "Option::is_none";
        readonly client: Client => "client", "Option::is_none";
        readonly client_factory: ClientFactory => "clientFactory", "Option::is_none";
        readonly fetch: ValueQuery<symbols::ValueFetch> => "fetch", "Option::is_none";
        readonly legacy_compat: bool => "legacyCompat", "Option::is_none";
        readonly allowed_origins: ReadonlyArray<String> => "allowedOrigins", "Option::is_none";
        readonly require_https: bool => "requireHttps", "Option::is_none";
        readonly allow_private_network: bool => "allowPrivateNetwork", "Option::is_none";
        readonly allow_redirects: bool => "allowRedirects", "Option::is_none";
        readonly validate_endpoint: JsFn<(Arg<symbols::Url, URL>,), Void> => "validateEndpoint", "Option::is_none";
        #[doc = "Opt-in deadline for discovery and each remote request; none by default."]
        readonly timeout_ms: f64 => "timeoutMs", "Option::is_none";
        readonly teardown_timeout_ms: f64 => "teardownTimeoutMs", "Option::is_none";
        readonly max_request_bytes: f64 => "maxRequestBytes", "Option::is_none";
        readonly max_response_bytes: f64 => "maxResponseBytes", "Option::is_none";
        readonly max_stream_events: f64 => "maxStreamEvents", "Option::is_none";
        readonly max_stream_bytes: f64 => "maxStreamBytes", "Option::is_none";
        readonly max_transport_bytes: f64 => "maxTransportBytes", "Option::is_none";
        readonly max_contexts: f64 => "maxContexts", "Option::is_none";
        readonly context_ttl_ms: f64 => "contextTtlMs", "Option::is_none";
        readonly streaming: bool => "streaming", "Option::is_none";
        readonly accepted_output_modes: ReadonlyArray<String> => "acceptedOutputModes", "Option::is_none";
        readonly history_length: f64 => "historyLength", "Option::is_none";
        readonly service_parameters:
            Index<RequestOptions, A2AAgentLinkOptionsServiceParametersKey> => "serviceParameters", "Option::is_none";
        readonly on_stream_event:
            JsFn<(Arg<symbols::Event, StreamResponse>,), Void> => "onStreamEvent", "Option::is_none";
    }
}

record! {
    exported named host LinkA2AAgentOptions
        extends [A2AAgentLinkOptions]
        flatten [base: A2AAgentLinkOptions] {
        readonly name: String => "name";
        readonly description: String => "description", "Option::is_none";
    }
}

record! {
    exported named host A2ALinkableTeam {
        method link_agent: JsFn<(Arg<symbols::Options, LinkAgentOptions>,), JsFn<(), Void>> => "linkAgent";
    }
}

literals! {
    internal inline A2AUnlinkReportStatus {
        Unlinked => "unlinked",
        Failed => "failed",
    }
}

record! {
    exported named data A2AUnlinkReport {
        readonly status: A2AUnlinkReportStatus => "status";
        readonly already_unlinked: bool => "alreadyUnlinked";
        readonly error: SupportSafeError => "error", "Option::is_none";
    }
}

publish! {
    emit_0
    imports [
        type_only [[AgentCard], [StreamResponse]] from "@a2a-js/sdk";
        type_only [[Client], [ClientFactory], [RequestOptions]] from "@a2a-js/sdk/client";
        type_only [[LinkAgentOptions]] from "@alvin0/ai-agent-sdk-core/agent";
        type_only [[SdkLogger], [SupportSafeError]] from "@alvin0/ai-agent-sdk-core";
    ]
    items [
        A2AAgentLinkOptions,
        LinkA2AAgentOptions,
        A2ALinkableTeam,
        A2AUnlinkReport,
    ]
}

pub mod symbols {
    symbols! {
        Event => "event",
        Options => "options",
        TypeAgentCard => "AgentCard",
        TypeClient => "Client",
        TypeClientFactory => "ClientFactory",
        TypeRequestOptions => "RequestOptions",
        TypeSdkLogger => "SdkLogger",
        TypeStreamResponse => "StreamResponse",
        TypeSupportSafeError => "SupportSafeError",
        TypeUrl => "URL",
        Url => "url",
        ValueFetch => "fetch",
    }
}
