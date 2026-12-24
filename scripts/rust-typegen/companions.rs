use super::Output;
use crate::companions;

macro_rules! companion_outputs {
    ($($package:literal $namespace:ident {
        $($path:literal => $module:ident $([$($emit:ident),+])?,)*
    })*) => {
        pub(super) const OUTPUTS: &[(&str, Output)] = &[
            $($(
                (
                    concat!("packages/", $package, "/src/", $path),
                    companion_outputs!(@output $namespace::$module $([$($emit),+])?),
                ),
            )*)*
        ];
    };
    (@output $namespace:ident::$module:ident) => {
        Output::Module(companions::$namespace::$module::emit_0)
    };
    (@output $namespace:ident::$module:ident [$($emit:ident),+]) => {
        Output::Sections(&[$(companions::$namespace::$module::$emit),+])
    };
}

companion_outputs! {
    "protocol-responses" protocol_responses {
        "wire.ts" => wire,
        "contract.ts" => contract,
    }
    "protocol-openai-chat-completions" protocol_openai_chat_completions {
        "contract.ts" => contract,
    }
    "protocol-anthropic-messages" protocol_anthropic_messages {
        "wire.ts" => wire,
        "contract.ts" => contract,
    }
    "testkit" testkit {
        "provider/types.ts" => provider_types,
    }
    "mcp" mcp {
        "client/api-types.ts" => client_api_types,
        "client/public-types.ts" => client_public_types,
        "client/connection-host.ts" => client_connection_host,
    }
    "provider-http" provider_http {
        "configurable/http-options.ts" => configurable_http_options,
        "configurable/runtime-types.ts" => configurable_runtime_types,
        "transport/bridge-types.ts" => transport_bridge_types,
        "transport/session-types.ts" => transport_session_types,
        "protocol/runtime-types.ts" => protocol_runtime_types,
    }
    "provider-codex" provider_codex {
        "usage-types.ts" => usage_types,
        "image-types.ts" => image_types,
        "common/store-types.ts" => common_store_types,
    }
    "mcp-server" mcp_server {
        "common/server-public-types.ts" => common_server_public_types,
        "server/advanced-types.ts" => server_advanced_types,
    }
    "observability-otel" observability_otel {
        "bridge-types.ts" => bridge_types [emit_0],
    }
    "provider-gemini" provider_gemini {
        "embedding-types.ts" => embedding_types,
    }
    "a2a" a2a {
        "client/types.ts" => client_types,
    }
    "observability-browser" observability_browser {
        "storage/indexeddb-types.ts" => storage_indexeddb_types [emit_0, emit_1],
    }
    "provider-copilot" provider_copilot {
        "common/store-types.ts" => common_store_types,
    }
    "protocol-gemini-interactions" protocol_gemini_interactions {
        "wire.ts" => wire,
        "contract.ts" => contract,
    }
    "provider-openai" provider_openai {
        "adapter-types.ts" => adapter_types,
        "embedding-types.ts" => embedding_types,
        "decisions/types.ts" => decisions_types,
    }
    "provider-antigravity" provider_antigravity {
        "types.ts" => types,
    }
    "sandbox" sandbox {
        "provider.ts" => provider,
    }
    "observability-node" observability_node {
        "journal/types.ts" => journal_types [emit_0, emit_1],
        "internal/rust-runtime.ts" => rust_runtime [emit_0],
        "diagnostic/wire-logger.ts" => diagnostic_wire_logger [emit_0],
    }
    "skill-filesystem" skill_filesystem {
        "provider/filesystem-types.ts" => provider_filesystem_types,
    }
    "sandbox-node" sandbox_node {
        "local-options.ts" => local_options,
    }
}
