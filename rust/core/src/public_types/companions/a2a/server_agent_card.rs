use super::super::super::*;

external! { data AgentProvider => TypeAgentProvider }
external! { data SecurityRequirement => TypeSecurityRequirement }
external! { data SecurityScheme => TypeSecurityScheme }

literals! {
    internal inline AgentCardFromDefinitionOptionsProtocolBindingJsonrpc {
        Jsonrpc => "JSONRPC",
    }
}

literals! {
    internal inline AgentCardFromDefinitionOptionsProtocolBindingHttpJson {
        HttpJson => "HTTP+JSON",
    }
}

literals! {
    internal inline AgentCardFromDefinitionOptionsProtocolBindingGrpc {
        Grpc => "GRPC",
    }
}

record! {
    internal inline data AgentCardFromDefinitionOptionsProtocolBindingVariantPart2 {
    }
}

union! {
    internal inline data AgentCardFromDefinitionOptionsProtocolBinding {
        Jsonrpc(AgentCardFromDefinitionOptionsProtocolBindingJsonrpc),
        HttpJson(AgentCardFromDefinitionOptionsProtocolBindingHttpJson),
        Grpc(AgentCardFromDefinitionOptionsProtocolBindingGrpc),
        Variant(Paren<And<String, AgentCardFromDefinitionOptionsProtocolBindingVariantPart2>>),
    }
}

record! {
    exported named data AgentCardFromDefinitionOptions {
        readonly url: String => "url";
        readonly protocol_binding:
            AgentCardFromDefinitionOptionsProtocolBinding => "protocolBinding", "Option::is_none";
        readonly version: String => "version", "Option::is_none";
        readonly provider: AgentProvider => "provider", "Option::is_none";
        readonly documentation_url: String => "documentationUrl", "Option::is_none";
        readonly icon_url: String => "iconUrl", "Option::is_none";
        readonly tags: ReadonlyArray<String> => "tags", "Option::is_none";
        readonly examples: ReadonlyArray<String> => "examples", "Option::is_none";
        readonly security_schemes: Readonly<Record<String, SecurityScheme>> => "securitySchemes", "Option::is_none";
        readonly security_requirements: ReadonlyArray<SecurityRequirement> => "securityRequirements", "Option::is_none";
        readonly require_https: bool => "requireHttps", "Option::is_none";
    }
}

publish! {
    emit_0
    imports []
    items [
        AgentCardFromDefinitionOptions,
    ]
}

pub mod symbols {
    symbols! {
        TypeAgentProvider => "AgentProvider",
        TypeSecurityRequirement => "SecurityRequirement",
        TypeSecurityScheme => "SecurityScheme",
    }
}
